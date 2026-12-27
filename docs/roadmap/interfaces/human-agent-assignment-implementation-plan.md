---
title: Human-Agent Assignment Implementation Plan
---
# Human-Agent Assignment Implementation Plan

This plan splits [human-agent assignment and knowledge transfer](human-agent-assignment-and-knowledge-handover.md)
into ten work packages in dependency order. It says what each package must deliver, what proves it,
and when a rollout must stop.

> **Current state (checked 2026-12-27):** None of the ten packages is built in the Rust version. The
> Python implementation that earlier versions of this plan called complete was removed. What remains is
> listed in [Current baseline and gaps](#current-baseline-and-gaps). Operational evidence is tracked in
> [#458](https://github.com/dotnetpower/fdai/issues/458).

> **Authority boundary:** The Console submits a typed request. It never receives permission to write to
> Microsoft Graph, and never acts as Thor. The ownership change, the human approval, the access change,
> and the use of new knowledge stay four separate effects, each checked on its own.

The removed implementation, with its module names and test counts, can be read in
[the version before the Rust correction](https://github.com/dotnetpower/fdai/blob/236701bc117adc5858dcdcfc376e782ce4c2abbe/docs/roadmap/interfaces/human-agent-assignment-implementation-plan.md).

## Delivery shape

Packages 1 to 4 give an assignment workflow that only observes. Package 5 is the first one that changes
a provider, and it stays in observation mode until it is promoted. Packages 6 to 8 add approval
continuity and knowledge capture without more access authority. Package 9 is the rollout. Package 10
adds report lines.

![Delivery shape. The main stages are Package 1 duty schema, Package 2 assignment core, Package 3 API and console, Package 4 ownership coordination, Package 5 IAM provisioner, Package 6 approval supervisor, Package 7 handover goals, Package 8 knowledge lifecycle, Package 9 production rollout.](../../diagrams/generated/fdai-roadmap-interfaces-human-agent-assignment-implementation-plan-01.en.svg)

## Current baseline and gaps

| Area | What the Rust version has | What is missing |
|------|---------------------------|-----------------|
| Directory | The Console can save people and assignments as audited records (`console_rs/src/domains/settings/part3b_iam_lifecycle.rs`). The sign-in role comes from the Entra App Role in the token (`console_rs/src/access_gate.rs`). | Lookup in the directory by an API that this plan describes; role group changes. |
| Access requests | A request and a separate decision, stored as records. Nobody can decide their own request, and the last Owner can't be removed. | Applying the decision in Microsoft Entra ID. A saved assignment doesn't change what a person may do at sign-in. |
| Ownership | The version 1 map and the Console assignments; see [ownership](agent-stewardship-and-handover.md). | Duties, cases, reviewed changes, coverage checks. |
| Scoped duties | A library file without a caller, `crates/core/fdai-domain-core/src/scoped_duty_planning.rs`. | Everything around it. |
| Approval | Var asks people, rejects self-approval, counts a quorum, and closes a question that nobody answers (`services_rs/core-control-plane/src/agent_runtime/agents/people.rs`). | Passing an unanswered question to the next person. |
| Knowledge handover | Database tables for receipts and packages (`migrations/services/0054_*`, `0058_*`, `0151_*`, `0153_*`). | Goals, invitations, review, and compilation. `GET /handover/goals/invitation` always answers that no invitation is available. |

## Contract decisions before coding

This section is a design. The routes, events, and state keys in it don't exist unless the table above
says so.

### Proactive ownership handover conversation

The server decides who may take part, from the reviewed ownership map. An agent name that the browser
sends is only a hint.

- The invitation route checks the signed-in person against the current map first.
- One session gets at most one invitation; a person gets at most two new ones in an ISO week.
- An invitation never blocks the Console. Ownership, identity, and open incidents or approvals are
  checked again before a turn is accepted.
- Every turn carries the goal id. The server checks the person, goal, agent, and session together.
- Uploaded files go through document ingestion first. A file becomes evidence only after the server has
  read the exact version, its uploader, its state, and its retention.
- Repeating a request returns the same result; the same key with other content is a conflict.

### Ownership schema migration

Version 2 adds `duty: primary | backup | escalation` to each accountable entry. The change only adds
fields:

1. The loader still reads version 1. It treats the first accountable person as `primary`, later ones as
   `backup`, and reports that the duties were derived.
2. A tool prints a version 2 candidate for review. It never edits the live file.
3. New cases always use version 2.
4. Enforcement needs version 2, one live primary, and one different live backup or escalation person.

### Assignment state

One revisioned case per assignment, in the same store and transaction as its audit entries:

| State key | Contents |
|-----------|----------|
| `human_assignment:case:<case_id>` | The unchanged intent, revision, requester, target, role, duties, goals, reviews, and effect receipts |
| `human_assignment:active:<subject_hash>:<agent>:<scope_hash>` | The current assignment without names |
| `handover_goal:<goal_id>` | Goal revision, required evidence, fatigue state, and review status |

A grant moves `draft -> pending_review -> approved -> ownership_pr_open -> ownership_merged ->
iam_applying -> active`. A removal has its own review and the opposite order: `approved ->
iam_applying -> iam_revoked -> ownership_pr_open -> revoked`. `rejected`, `degraded`, and `superseded`
are final or held. A write with an old revision is refused.

### Commands, events, and actions

The Operator service may create a case but can't apply its effects. It stores the authenticated command
in its own table; Core reads that table and alone writes cases. Forseti validates, Var checks the
independent review, Saga records the result, and only then does Muninn store the case. Missing,
expired, or mismatching evidence holds the case and is audited.

| Contract | Purpose |
|----------|---------|
| `POST /iam/assignment-cases` | An Owner submits an unchangeable intent with an idempotency key |
| `GET /iam/assignments` | Role, duty, coverage, case, and handover together |
| `GET /iam/assignment-cases/{case_id}` | Effect receipts, audit references, and failure state |
| `human.assignment.requested` | Starts Forseti's validation and Var's review |
| `human.assignment.ownership_merged` | The signed webhook proves which revision was merged |
| `human.assignment.activated` | An independent membership check came first |
| `handover.goal.requested` | An agent publishes one knowledge need |
| `GET /handover/readiness` | Owner-only observation report, never an approval |

Two action types would be needed, `ops.apply-human-access` and `ops.revoke-human-access`, both starting
in observation mode. Neither is in `rule-catalog/action-types/`.

## Dependency-ordered work package sequence

### Package 1 - Operational ownership v2 and coverage

**Deliver:** version 2 of the map, the migration tool, and coverage findings. **Exit:** the existing
version 1 file loads with findings, a generated candidate is always the same, and version 2 rejects a
missing primary, a missing backup, cycles, duplicates, and coverage that rests only on departed people.

### Package 2 - Assignment case core

**Deliver:** the case model and its transitions. **Exit:** no transition skips review or the ownership
merge, and no case becomes active without both effect receipts.

### Package 3 - Observation-only API and Assignments tab

**Deliver:** the routes above and a Console view. **Exit:** an Owner can submit and follow a case,
other roles can't, and neither the Operator service nor the browser holds a Graph credential.

### Package 4 - Ownership PR coordination

**Deliver:** one draft pull request per case, and matching of the signed merge to the case. **Exit:** a
repeated request or webhook gives one pull request and one receipt; a changed file holds the case.

### Package 5 - Governed Entra membership apply

**Deliver:** an isolated writer that adds or removes one person in one of four configured FDAI role
groups.

- **Approval:** Reader or Contributor access needs one eligible Owner; Approver or Owner access needs
  two. The requester and the target never count. The approval covers the exact action and lasts five
  minutes.
- **Order:** the ownership change merges first for a grant. For a removal, access goes first and
  replacement coverage is checked before.
- **Effect:** an accepted Graph call isn't success. Another component reads the membership back.
- **Limits:** the writer can't create groups, use BreakGlass, or touch dynamic or role-assignable
  groups. `GroupMember.ReadWrite.All` covers the whole directory, so the allow list in code is the only
  narrower limit.
- **Recovery:** undoing a change is a new, approved action on the change that this system made. An
  unknown result is never repeated or reversed automatically.

**Exit:** no target mismatch in observation mode, then add, check, remove, and restore drills outside
production, then a separate promotion.

### Package 6 - Human non-response supervisor

**Deliver:** when nobody answers in time, the unchanged request moves to the next person in a fixed
order: primary, backup, escalation, maintainer. A schema and examples are in
`rule-catalog/escalation-ladders/`; no Rust code reads them. **Exit:** the action never changes, only one
decision counts, and running out of people ends without an action.

### Package 7 - Proactive knowledge transfer goals

**Deliver:** goals with six evidence slots, invitations with a budget, and independent review.
**Exit:** sign-in never waits for a handover, and a goal changes no access and no autonomy.

### Package 8 - Evidence, source checks, and inert semantic packages

**Deliver:** agents that check the source themselves and turn reviewed documents into private rule and
ontology candidates. **Exit:** a withdrawn source removes its candidates, a conflict asks a person, and
a package activates nothing by itself.

### Package 9 - Production rollout and operations

**Deliver:** a report of counts, invalid records, and gaps. **Exit:** drills for identity, access,
GitHub, notification, rollback, and restart, plus the evidence in the rollout table. The report itself
never says that the system is ready.

### Package 10 - Human report lines and approval routing

**Deliver:** confirmed report lines and routing to the nearest eligible person, as described in
[human report lines](human-report-lines-and-approval-routing.md). **Exit:** a report line grants no
approval authority, and a stale route is refused.

## Current-change evidence and remaining scope

Earlier versions of this section listed review rounds, test counts, and CI runs for the Python
implementation. They don't apply to the Rust version, which has no code for these packages. The dated
record is in the [implementation ledger](../../roadmap-implementation/interfaces/human-agent-assignment-implementation-plan.md).

The remaining scope is all ten packages. Before coding, decide how the audited assignments that the
Console already saves relate to the case model.

## Focused validation by package

Each package needs tests for its own exit conditions, close to the code that it adds. Packages 3 and 7
also need Console tests with keyboard and long-text checks, and Package 5 needs tests in which the
provider times out, accepts twice, or answers late. No such tests exist today.

## Rollout evidence and stop conditions

| Stage | Required evidence | Stop or demote when |
|-------|-------------------|---------------------|
| Assignment observation | 30 days or 100 cases; no invalid subject and no coverage escape | Any case shows the wrong person, role, agent, or scope |
| Access observation | Exact planned group and person in every case | Any target mismatch or an unredacted provider answer |
| Access enforcement outside production | 20 add and remove cycles; all converge; rollback drill | A wrong membership, an unverifiable receipt, or a failed rollback |
| Escalation observation | Historical timing replay plus 50 live approvals | A duplicate decision, a changed action, or an ineligible person |
| Handover pilot | 20 people; opt-out and completion measured | A budget breach, blocked sign-in, or an accepted goal without a citation |
| Knowledge pilot | Access, deletion, citation, and conflict tests pass | Content crosses an access boundary, or an unreviewed candidate is used |

## Definition of complete

- [ ] An Owner search returns the exact live Entra person with current role and duties.
- [ ] Version 2 enforces one primary and one different backup or escalation person.
- [ ] One case links the review, ownership change, access receipt, and audit.
- [ ] The Operator service and the browser never receive credentials that can change memberships.
- [ ] A grant follows the reviewed ownership merge; a removal has its own review.
- [ ] An unanswered approval moves on by stored deadlines and ends as an audited no-op.
- [ ] A handover respects the fatigue limits and never blocks access.
- [ ] An accepted goal cites admitted evidence.
- [ ] Restart, duplicate, outage, revoke, rollback, and demotion drills pass.
