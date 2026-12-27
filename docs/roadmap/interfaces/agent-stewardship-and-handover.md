---
title: Agent Operational ownership and Ownership handover
---
# Agent Operational ownership and Ownership handover

How the humans who used to do operational work are mapped onto FDAI's 15-agent
pantheon, so that when FDAI takes over a task there is a named, accountable human
behind each agent for escalation, review, and knowledge handover.

This is a **separate axis** from
[user-rbac-and-identity.md](user-rbac-and-identity.md). RBAC answers "who may
operate FDAI" (Reader / Contributor / Approver / Owner). Stewardship answers "who
owned this work before FDAI, and who is now accountable for this agent's domain".
A person is typically in both models (an Approver who is also Var's steward), but
the two are resolved and validated independently.
Human-to-human management relationships are a third independent axis defined by
[Human report lines and approval routing](human-report-lines-and-approval-routing.md). A steward or
manager gains no approval capability from either relationship.

> Customer-agnostic: every objectId, group id, and name below is a **placeholder**
> (all-zero UUID). Deployment configuration supplies the real Entra values
> ([generic-scope.instructions.md](../../../.github/instructions/generic-scope.instructions.md)).

## Implementation status

> **Current state (checked 2026-12-27):** The Rust version stores and shows who is responsible for
> each agent. It doesn't act on it yet: nothing sends a notification to a steward, resolves a group,
> checks for a departed person, validates the map, or drafts a map from a document. Sections 3 to 11
> mix rules that hold today with a design; each one says which part isn't built.

### Implementation scope

| Area | State | Present files | Notes |
|------|-------|---------------|-------|
| Generic map | implemented | `config/agent-stewardship.yaml` | Version 1 with placeholder ids for all 15 agents. |
| Projection for the Console | implemented | `services_rs/core-control-plane/src/catalog_materializer.rs`; `catalog_sync.rs` | Core reads the map and the `FDAI_MAINTAINERS` and `FDAI_STEWARD_<AGENT>` settings at startup and saves the result in the database. It writes `is_clean: true` and an identity status of `verified` without checking anything, so don't read either value as a result. |
| Handover page and assignments | implemented | `console_rs/src/domains/agents/part1_pantheonagentmeta.rs`; `console_rs/src/repos/agents/part2_actor_summary.rs`; `console_rs/src/domains/settings/part3_settings_iam_azure_groups_ge.rs` | An operator can assign people on the handover page or in the access settings. Each change is saved in the database with an audit entry and is laid over the map. It grants no role. |
| Map validation and version 2 migration | not-started | none | No Rust code rejects a wrong map, and no check runs in CI. |
| Escalation order, person channels, group expansion | not-started | none | Not built in the Rust version. |
| Departed-person check | not-started | none | Not built in the Rust version. |
| Handover from documents | not-started | none | Not built in the Rust version. The routes `/ingestion/uploads/*` and `/ingestion/webhooks/github/*` are registered but do nothing. |

### Implementation history

The dated history, including the removed Python implementation, is in the
[implementation ledger](../../roadmap-implementation/interfaces/agent-stewardship-and-handover.md).

### Remaining work

- [ ] Validate the map when Core loads it, and store the real findings and identity status instead of
  fixed values.
- [ ] Use the map for notifications, or say in the Console that an assignment is a record only.
- [ ] Decide whether the handover from documents is still wanted before building section 11.

## 1. Design principles

1. **Overlay, never a repointing.** Stewardship maps humans to agents for
   accountability and notification only. It MUST NOT change any pantheon
   `ActionType` role binding. The five fork-locked fields (`initiators`, `judge`,
   `executor`, `approver`, `auditor`) stay exactly as
   [agent-pantheon.md](../agents/agent-pantheon.md) declares them. A steward is
   *not* granted the executor identity by being a steward.
2. **Multiple humans per agent.** A role can be held by several people. Every
   agent maps to a **list** of stewards (personal Entra OIDs and/or Entra group
   objectIds), not a single owner.
3. **A maintainer floor.** FDAI itself needs a named owner. There MUST be at least
   **1** maintainer (fail-fast) and **2** are recommended (warn). The maintainer is
   the final escalation target for any agent with no live steward.
4. **Fail toward a human.** An unmapped agent, a stale steward OID, or a missing
   maintainer degrades to "escalate to the maintainer", never to "silently
   unowned".
5. **The Console never writes the map file.** People can assign stewards in the Console, and those
   assignments are audited database records that lie over the file. The file itself changes only
   through a reviewed pull request
   ([app-shape.instructions.md](../../../.github/instructions/app-shape.instructions.md)).
6. **Every change must be notified and audited.** Today the audit half holds for Console assignments.
   Nothing notifies the affected people yet.
7. **Autonomy is an ownership alternative.** `accept_autonomous` is valid only when the Agent has
  no accountable owner. A configuration that declares both is rejected because it creates two
  contradictory escalation routes.

## 2. Concepts and vocabulary

Reuse these terms verbatim in code, config, and docs.

| Term | Meaning |
|------|---------|
| **agent-steward** | A human (or team) accountable for an agent's domain. The person who did this work before FDAI, now supervising the agent and receiving its escalations. |
| **handover-map** | The full mapping of all 15 pantheon agents to their stewards. The artifact produced by an onboarding handover. |
| **maintainer** | A human accountable for the FDAI platform itself. Min 1 (hard), rec 2 (warn). Final escalation for unmapped agents. |
| **responsibility (RACI-lite)** | Each steward entry is tagged `accountable` or `informed`. Every agent MUST have at least one `accountable` steward unless it is explicitly `accept_autonomous`. |
| **duty** | Schema v2 ordering within accountable owners: `primary`, `backup`, or `escalation`. Informed subjects have no duty. |
| **accept_autonomous** | An explicit acknowledgement that an agent runs fully autonomously with no domain steward. Escalation falls back to the maintainer. Requires a `reason`. |
| **escalation-chain** | The ordered notification path for an agent: `accountable` stewards -> `informed` stewards -> maintainer, with a per-hop timeout. |
| **bus-factor** | The number of distinct `accountable` humans who know an agent's domain. A bus-factor of 1 is a tracked risk (warn). |

### RACI-lite, not full RACI

Full RACI (Responsible / Accountable / Consulted / Informed) is more than a
handover needs and invites bikeshedding. This model keeps two tags:

- **accountable** - on the escalation hot path; is paged first; must be a human
  who can act or delegate.
- **informed** - notified for awareness (change notifications, post-incident), not
  on the first escalation hop.

"Responsible" collapses into the agent itself (FDAI does the work) and "Consulted"
collapses into `informed`.

## 3. Relationship to RBAC and notifications

```text
                 who may operate FDAI            who owns the work
                 (user-rbac-and-identity)        (this doc)
 human  ------>  Role: Reader/Contributor/    +   Steward-of: {agents...}
                 Approver/Owner/BreakGlass         responsibility: accountable|informed
                        |                                   |
                        v                                   v
                 capability gate                    escalation + change-notify
                 (core/rbac)                         (core/stewardship -> core/notifications)
```

- **RBAC gates the action** (can this person approve the HIL request at all?).
- **Stewardship routes the notification** (which person for *this* agent gets
  paged first?).
- A steward who is paged to approve a HIL request still passes through the RBAC
  `Approver` capability check and the no-self-approval check. Being a steward
  grants no approval capability by itself.

## 4. Data model

### 4.1 Config artifact

`config/agent-stewardship.yaml` (fork supplies real values; upstream ships placeholders). New
deployment maps use version 2. The tracked upstream compatibility map remains version 1 until a
deployment supplies real, distinct backups:

```yaml
stewardship:
  version: 2

  # FDAI platform owners. Min 1 (fail-fast), rec 2 (warn on 1).
  maintainers:
    - oid: "00000000-0000-0000-0000-000000000000"   # Entra user objectId
    - oid: "00000000-0000-0000-0000-000000000000"

  # Optional per-person notification channel binding (person OID -> channel-id
  # known to notifications-matrix.yaml). Missing entries fall back to the
  # agent's category route in the matrix.
  channels:
    "00000000-0000-0000-0000-000000000000": teams-hil-prd

  # Escalation timing (seconds per hop before advancing to the next tier).
  escalation:
    hop_timeout_seconds: 900        # accountable -> informed -> maintainer

  # All 15 pantheon agents MUST appear. A subject is a personal OID or an
  # Accountable entries declare duty: primary|backup|escalation.
  # Informed entries have no duty.
  agents:
    Odin:
      stewards:
        - { kind: user,  id: "00000000-0000-0000-0000-000000000000", responsibility: accountable, duty: primary }
        - { kind: user,  id: "00000000-0000-0000-0000-000000000001", responsibility: accountable, duty: backup }
        - { kind: group, id: "00000000-0000-0000-0000-000000000000", responsibility: informed }
    Thor:
      stewards:
        - { kind: user,  id: "00000000-0000-0000-0000-000000000000", responsibility: accountable, duty: primary }
        - { kind: user,  id: "00000000-0000-0000-0000-000000000001", responsibility: accountable, duty: escalation }
    Loki:
      accept_autonomous:
        reason: "Chaos proposals are always HIL; no standing domain owner."
      stewards: []
    # ... all 15: Odin, Thor, Forseti, Huginn, Heimdall, Vidar, Var, Bragi,
    #     Saga, Mimir, Muninn, Norns, Njord, Freyr, Loki
```

### 4.2 Env-var overrides

A deployment can replace single slots without editing YAML. Core reads these settings when it builds
the projection:

| Env var | Effect |
|---------|--------|
| `FDAI_MAINTAINERS` | Comma-separated object ids; replaces the `maintainers` list. |
| `FDAI_STEWARD_<AGENT>` | Comma-separated `user:<oid>` or `group:<oid>` tokens; replaces that agent's entry. The first is the primary and the second is the backup. |

### 4.3 Compatibility and migration

The shipped map is version 1. Core copies the entries as they are, so a version 2 map also reaches the
Console, but nothing checks its duties. A migration command and its rule are a design that isn't
built: it would write a new file, never edit its input, and stop instead of picking a person when an
agent has only one accountable subject.

### 4.4 Agent-name integrity

The 15 keys under `agents:` must be exactly the pantheon names. Core looks each fixed name up in the
map, so a misspelled key is ignored and that agent shows as unassigned. No test or check compares the
file with the pantheon today.

## 5. FDAI maintainer rules

> **Not built in the Rust version.** This section is a design. Core counts the maintainers for the
> Console, but it doesn't refuse to start without one and escalates nothing to them.

- **Floor (fail-fast):** 0 maintainers is a startup `ValueError`. FDAI does not
  boot the stewardship layer unowned.
- **Recommendation (warn):** exactly 1 maintainer logs a `stewardship_maintainer_single`
  warning and surfaces a console banner. 2+ is clean.
- **Succession:** when a maintainer OID goes stale (removed from Entra, see 7.3)
  and the live count drops to 1, the warning escalates to a **hard banner** asking
  an Owner to appoint a replacement. It does not block the control loop; it blocks
  a clean validation state.
- **Final escalation:** any agent that resolves to zero live stewards routes its
  escalation to the maintainer set.

## 6. Runtime effect: notification and escalation (decision B)

> **Not built in the Rust version.** This section is a design. No Rust code builds a recipient list
> from the map, so an approval request or a degraded state reaches the channels in
> [channels-and-notifications](channels-and-notifications.md), not a named steward.

Stewardship is wired into [channels-and-notifications](channels-and-notifications.md)
so an agent's domain steward is notified first for that agent's events.

### 6.1 Escalation chain

For an agent event that needs a human (HIL request, degraded state, workflow-change
request), `core/stewardship` builds an ordered recipient list:

1. the agent's primary accountable stewards,
2. then backup accountable stewards,
3. then domain escalation stewards,
4. then informed stewards,
5. then the maintainer set.

The plan carries a `hop_timeout_seconds` hint for each person tier. Stewardship owns recipient
ordering, not a human non-response timer. Channel delivery failure uses the notifications matrix
`on_all_fail: hil_escalate` path. The separate
[escalation and standing authority](../decisioning/escalation-and-standing-authority.md)
supervisor owns post-delivery non-response; its periodic shadow tick records due observations
without advancing the recipient ladder.

### 6.2 Person -> channel bridge

The notifications matrix routes by **channel-id**, but a steward is a **person**.
The bridge resolves, in order:

1. an explicit `channels[<oid>]` binding in `agent-stewardship.yaml`,
2. otherwise the agent's category route in `notifications-matrix.yaml`
   (the person is reached on the domain channel).

A group-objectId steward always resolves through the matrix category route (a
group has no single personal channel).

### 6.3 Group accountable owners

A `kind: group` steward means "whoever is in this Entra group is a steward". The
resolver expands it to the group's members through an injected
`GroupMembershipProvider` (Graph-backed in a fork, static in tests). Expansion is
best-effort: if the provider is unavailable, the group is treated as one opaque
`accountable` unit routed on the domain channel, and a warning is logged. The
control loop never blocks on Graph.
The Operator service uses a separate `StewardshipIdentityDirectory` read port to display an exact
group. The human-assignment exact-user lookup does not accept a group merely because this
read-only view can resolve one.

## 7. Validation gates (the verification surface)

> **Not built in the Rust version.** This section is a design. Core loads any map that parses, and no
> check runs in CI.

Handover correctness is safety-relevant, so validation is layered.

### 7.1 Loader fail-fast (`load_stewardship_from_mapping`)

Hard errors (raise `StewardshipValidationError`, block a clean boot of the layer):

- a schema `version` other than `1` or `2`,
- fewer than 1 maintainer,
- duplicate real maintainer OIDs or duplicate steward subjects,
- an `agents:` block missing any of the 15 pantheon names, or naming an unknown
  agent,
- an agent with neither an `accountable` steward nor `accept_autonomous`,
- an `accept_autonomous` without a `reason`,
- a malformed subject (`kind` not in {user, group}, id not a UUID shape),
- in v2, an accountable subject without a valid duty, an informed subject with a duty, or a
  non-autonomous agent without primary plus distinct backup/escalation coverage,
- a non-UUID personal-channel key, malformed environment token, or any forbidden
  pantheon role field,
- when `FDAI_STEWARDSHIP_REQUIRE_BINDINGS=1`, any steward or maintainer id left at the
  all-zero placeholder. Every deployed environment that binds a stewardship map must set this
  flag explicitly; fork status is irrelevant.

### 7.2 Non-blocking detected issues (warn, surfaced in the coverage report)

- exactly 1 maintainer (`maintainer_single`),
- an agent whose bus-factor (distinct accountable humans) is 1 (`bus_factor_one`),
- a v1 agent whose duties are inferred (`duty_derived`, informational),
- a v1 agent with no inferred backup (`backup_missing`),
- a person who is `accountable` for more than `N` agents (`over_assigned`,
  default N=5, configurable),
- an agent relying on `accept_autonomous` (`autonomous_no_steward`, informational).

### 7.3 Stale-OID detection

An injected `IdentityDirectory` (Graph-backed in a fork, static in tests) is asked
to confirm each maintainer/steward OID still resolves to an active account. A
missing OID produces a `stale_oid` finding and the person is dropped from live
escalation (falling through to the next tier / maintainer). This runs off the hot
path (scheduled), never inline in the control loop. Production stores transition-only findings and
a separate last-success heartbeat. The read-only `/stewardship` response merges stale findings only
when the heartbeat is unexpired and names the same state revision.

### 7.4 CI gate

A check in CI would confirm that:

- the YAML parses and holds exactly the 15 agent names,
- the file declares no ActionType role field (`executor`, `judge`, `approver`, `initiators`,
  `auditor`), because those live only in the fork-locked ontology,
- the tracked file holds only placeholder ids, while a deployment supplies real ones.

## 8. Workflow-change notification and audit

> **Not built in the Rust version.** This section is a design. No Rust code opens a draft pull request
> for a map change, receives the GitHub webhook, or notifies the affected stewards.

A "defined workflow" is any governance artifact that says how work flows:
`rule-catalog/workflows/*.yaml`, `config/agent-stewardship.yaml`, and
`config/notifications-matrix.yaml`. When a person wants to change one:

1. **Draft pull request.** The GitHub App authors the change. CODEOWNERS, no self-approval, and the
   quorum rule apply.
2. **Notify the people it affects.** The accountable and informed stewards of the affected agents, plus
   the maintainers, learn who wants to change what.
3. **Audit.** An append-only entry records the actor, the artifact, a before and after summary, the
   correlation id, the time, and the decision.

The people who answer for an agent are the people who hear that its governing workflow is about to
change, and the change stays on record.

## 9. Console Agent oversight surface

The Console page **Agents > Handover** (`/agents/handover`) shows the 15 agents with their primary and
backup people, the maintainers, and which agents run without a steward. It reads the saved projection
and lays the assignments that people made in the Console over it.

- `GET /api/v1/agents/handover` returns the page data. It asks the Operator service for
  `/stewardship` first; that path doesn't exist there, so the database read answers.
- `POST /api/v1/agents/handover/stewards` saves the primary and backup person of one agent, together
  with an audit entry. It needs database writes to be on.
- `POST /api/v1/settings/iam/assignments` saves the same kind of assignment from the access settings.
  When both screens set the same duty, the later change wins.

Every answer carries `grants_execution_authority: false`. An assignment changes no role, approval
right, or execution right. The screens never write `config/agent-stewardship.yaml` and hold no Git
credential. A file upload that turns into a reviewed draft map isn't built (section 11).

## 10. Security and safety

- Stewardship never holds or grants the executor identity.
- An assignment made in the Console is an audited database record. It isn't an approval, and it doesn't
  change the reviewed file.
- Object ids are the only identity that routing may use. A name or an email is information only.
- No customer-identifying value enters this repository; a deployment supplies real ids.

## 11. Ownership handover bootstrap (document ingestion)

> **Not built in the Rust version.** This section is a design. The document ingestion service stores a
> document that is posted to `/documents/ingest`, but nothing extracts owners from it.

Instead of filling the map by hand, an operator could upload existing documents (RACI matrices,
on-call schedules, organization charts, runbooks) and get a **draft** map to review
([issue #23](https://github.com/dotnetpower/fdai/issues/23)). The draft is never applied on its own.

1. **Structured extraction.** Without a model, only the explicit form
   `Agent: <name>; responsibility: <value>; subject: <kind>; identity: <display name>` counts. Role
   keywords or capitalized names in free text never choose a person.
2. **Model interpretation.** Other text may go to a model, but only when a second, independent review
   agrees and each proposal quotes the exact line that names the person. Without a configured model the
   step proposes nothing.
3. **Identity resolution.** Only a directory lookup assigns an object id, and only for one exact active
   match. No match or several matches are flagged, never guessed.
4. **Confidence floor.** Proposals below the floor, unresolved people, and agents without an owner are
   listed for a human.

The result would become one draft pull request that a person reviews and merges. The lifecycle around
it is in [agent-stewardship-operations.md](agent-stewardship-operations.md).

## 12. Out of scope (tracked separately)

- Non-Azure identity providers (TBD per
  [FDAI Core Principles](../../../.github/copilot-instructions.md#fdai-core-principles-must)).
