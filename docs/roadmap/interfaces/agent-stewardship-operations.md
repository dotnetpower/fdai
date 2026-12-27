---
title: Agent Operational Ownership Lifecycle
---
# Agent Operational Ownership Lifecycle

This page is the design for keeping the ownership map current: how it is checked at startup, how a
departed person is found, how a handover turns into a reviewed change, and how the merged change is
recorded. The map itself and its vocabulary are in
[Agent operational ownership and ownership handover](agent-stewardship-and-handover.md).

> **Current state (checked 2026-12-27):** This lifecycle isn't built in the Rust version. No Rust code
> checks the map at startup, looks up a person in Microsoft Entra ID, opens a draft pull request,
> receives the GitHub webhook, or runs a membership change. Two things exist: the saved projection and
> the audited assignments that the Console shows (see
> [the map document](agent-stewardship-and-handover.md#9-console-agent-oversight-surface)), and
> Terraform inputs that no Rust service reads. [#458](https://github.com/dotnetpower/fdai/issues/458)
> tracks operational acceptance.

The text of the removed Python implementation, including its evidence, stays readable in
[the version before the Rust correction](https://github.com/dotnetpower/fdai/blob/236701bc117adc5858dcdcfc376e782ce4c2abbe/docs/roadmap/interfaces/agent-stewardship-operations.md). Its results
don't describe the present code.

## Design at a glance

The lifecycle has four independent safety boundaries:

1. **Startup readiness** loads the map in production and rejects placeholder identities.
2. **Scheduled health** checks active people away from the control loop and audits only a change of
   state.
3. **Draft delivery** turns a grounded handover into one draft pull request, however often it runs.
4. **Merge observation** verifies the GitHub signature, reads the merged content again, writes the
   audit entry, and notifies the new owners.

![Design at a glance. The main stages are Terraform bindings, Production startup validation, GET /stewardship, Scheduled Entra liveness check, Guided registration form, Grounded handover upload, Durable handover draft, Idempotent draft governance PR, Git review and approval, Signed merge webhook, GitHub files and merged YAML re-read, Append-only Saga audit.](../../diagrams/generated/fdai-roadmap-interfaces-agent-stewardship-operations-01.en.svg)

## Implementation status

### Implementation scope

| Area | State | Present files | Notes |
|------|-------|---------------|-------|
| Terraform inputs and completeness checks | in-progress | `infra/production-gates.tf`; `infra/variables.tf` | Terraform requires a maintainer and a binding for every non-autonomous agent, and passes them to the containers. Core reads only `FDAI_MAINTAINERS` and `FDAI_STEWARD_<AGENT>`, for the Console projection. |
| Startup validation and `GET /stewardship` | not-started | none | Not built. The Operator service answers `404`. |
| Scheduled identity health | not-started | none | Not built. |
| Handover upload, draft, and draft pull request | not-started | `services_rs/document-ingestion-api/src/migrated/http.rs` | The upload and draft routes are registered but hold no logic. |
| GitHub webhook and merge audit | not-started | `services_rs/document-ingestion-api/src/migrated/http.rs` | The webhook route is registered but holds no logic. It verifies no signature. |
| Membership change and recovery | not-started | none | Not built. See [the assignment plan](human-agent-assignment-implementation-plan.md). |
| Readiness report | not-started | none | Not built. |

### Implementation history

The dated history, including the removed Python implementation, is in the
[implementation ledger](../../roadmap-implementation/interfaces/agent-stewardship-operations.md).

### Remaining work

- [ ] Decide whether the map stays a reviewed file or becomes a Console record, because the Console
  already saves assignments without a pull request.
- [ ] Build startup validation and the identity check first; the later steps depend on them.
- [ ] Remove the Terraform inputs that nothing reads if draft delivery isn't wanted.

## Lifecycle contracts

Everything in this section is a design.

### Production startup

The service that shows the map loads it before it opens its routes, with the same settings that the
process runs with. A deployment supplies at least one real maintainer (two recommended), an
accountable binding for every non-autonomous agent, and a directory to check people against. The
loader rejects a missing agent, a placeholder id, a malformed subject, and an agent that declares both
an owner and `accept_autonomous`.

### Scheduled identity health

A worker checks the maintainer and user ids on a schedule, at least 60 seconds apart. It stores the
current findings with a revision, and separately the time of the last successful check with an expiry.

- An unchanged result refreshes only the last success and writes no audit entry.
- A change between clean and stale updates the findings and writes one audit entry in the same
  transaction.
- When the directory doesn't answer, the worker logs the error type and tries again. It doesn't mark
  everyone as gone and doesn't refresh the last success.
- The page shows the findings only when both records are valid, match, and aren't expired. Otherwise it
  shows that the identity check is unavailable and keeps the map visible.

### Draft PR creation

A stored draft becomes one pull request for `config/agent-stewardship.yaml`. The draft only adds to the
current validated map: it never removes an owner and never makes an agent autonomous. A person makes
any removal in the review.

| Field | Value |
|-------|-------|
| Target path | `config/agent-stewardship.yaml` |
| Labels | `shadow`, `governance`, `stewardship` |
| Idempotency key | `handover:<upload_id>` |
| Rollback | Revert the merged configuration commit |
| Actor | The signed-in person who uploaded the document |

The publisher looks for an existing branch before it writes, so a retry finds the first pull request
instead of opening a second one, even after a crash between the remote and the local write.

### Scoped ownership review

A duty can apply to one scope and one time range instead of the whole map. Such a duty needs two
independent Owners, a fixed fallback person, and an end date. A replacement can't bring an old duty
back while a source is unavailable. No group declaration grants a role or document access.

### Governed membership and recovery

Changing a person's Entra group membership is a privileged action. It belongs to an isolated writer
identity, not to Core or the Console, and follows
[the execution plan](human-agent-assignment-implementation-plan.md#package-5---governed-entra-membership-apply):
one eligible approver for Reader or Contributor access, two for Approver or Owner access, an
independent check of the effect, and a new approval for the inverse change.

### Read-only handover readiness

An Owner-only report counts sampled cases, invalid rows, and open gaps. It expires after ten minutes,
sends no alert, and never says that the installation is ready.

### Merge observation

The webhook uses the GitHub signature instead of a user sign-in, and accepts at most 1 MiB. In order,
it:

1. compares the signature in constant time,
2. requires a delivery id and the configured repository,
3. requires a merged pull request with a merge commit,
4. checks that the change touches `config/agent-stewardship.yaml`,
5. reads that file again at the merge commit and validates it,
6. computes the affected agents from the old and the new map,
7. claims the delivery together with its audit entry, so a repeat changes nothing,
8. notifies the affected owners and the maintainers.

A GitHub login is recorded as `github:<login>`; it isn't presented as an Entra object id.

## Affected-owner calculation

- A changed agent block affects only that agent.
- A change to the maintainers, the personal channels, or the escalation limits affects all 15 agents.
- A workflow file affects the agents that it names.

A request notifies the owners in the current map. A merge notifies the owners in the merged map.

## Deployment configuration

Terraform still accepts these inputs and passes them to the containers. Apart from the first two, no
Rust service reads them, so setting them changes nothing today. Keep
`enable_stewardship_governance` off.

| Input | Runtime setting | Storage |
|-------|-----------------|---------|
| `stewardship_maintainers` | `FDAI_MAINTAINERS` | plain environment configuration |
| `stewardship_agent_bindings` | `FDAI_STEWARD_<AGENT>` | plain environment configuration |
| `gitops_owner`, `gitops_repo` | `FDAI_GITOPS_OWNER`, `FDAI_GITOPS_REPO` | plain environment configuration |
| `github_app_client_id`, `github_app_installation_id` | `FDAI_GITHUB_APP_CLIENT_ID`, `FDAI_GITHUB_APP_INSTALLATION_ID` | plain environment configuration |
| `github_app_private_key` | `FDAI_GITHUB_APP_PRIVATE_KEY` | Key Vault reference only |
| `github_webhook_secret` | `FDAI_GITHUB_WEBHOOK_SECRET` | Key Vault reference only |

An implementation should use a GitHub App with only content, pull request, metadata, and label
permissions, and short-lived installation tokens. Never put a secret value in chat, on a command line,
or in the repository.

## Failure and recovery

| Failure | Intended behavior | Recovery |
|---------|-------------------|----------|
| Placeholder or missing owner | The plan or the startup fails | Supply real bindings and restart. |
| Directory unavailable | The current map stays usable; nobody is marked as gone | The next scheduled check. |
| Publishing interrupted | A retry uses the same upload id | The existing pull request is found and reused. |
| Notification fails | The router tries its fallbacks, then keeps the item for a person | Repair the channel and send again from the audit record. |
| Invalid webhook signature | The request is rejected before any GitHub call | Correct the webhook secret. |
| Repeated merge delivery | Nothing changes | None needed. |

## Verification

No check exists for this lifecycle today: the old check script was removed with the
Python version. After it is built, verify in a deployment that placeholder ids stop the start, a
stale person appears and clears with one audit entry each way, one upload gives one pull request, and
one merge gives one audit entry and one notification. The
[operational validation guide](../../user-guide/guides/validate-ownership-handover.md) describes how to
keep that evidence.

## Related docs

| To learn about | Read |
|----------------|------|
| Remaining speech and operational evidence | [Validation guide](../../user-guide/guides/validate-ownership-handover.md) |
| Ownership schema and handover concepts | [agent-stewardship-and-handover.md](agent-stewardship-and-handover.md) |
| Notification routes and fallback | [channels-and-notifications.md](channels-and-notifications.md) |
| Human authorization | [user-rbac-and-identity.md](user-rbac-and-identity.md) |
| Azure deployment inputs | [../deployment/deploy-and-onboard.md](../deployment/deploy-and-onboard.md) |
