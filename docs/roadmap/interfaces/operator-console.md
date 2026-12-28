---
title: FDAI Console Conversations
---
# FDAI Console Conversations

This document covers how a person talks to FDAI: what the chat may do, what it may never do, and which
channels exist. It is also the entry point to the detailed Console documents.

> **Current state (checked 2026-12-27):** The Rust Console has a web chat, and the Operator service has a
> Slack chat. Both answer from the same records. Teams chat, a command line chat, a role-based tool
> catalog, and temporary BreakGlass elevation aren't built. The earlier text described the older web
> client in `console/` and removed Python services. It is in
> [the version before the Rust correction](https://github.com/dotnetpower/fdai/blob/236701bc117adc5858dcdcfc376e782ce4c2abbe/docs/roadmap/interfaces/operator-console.md).

> Every channel id, model name, resource id, and group name here is a placeholder. A deployment gives its
> own values through configuration.

## Common answer presentation

- The answer starts with what the person asked for. The records, the steps, and the model come after it
  and can be opened.
- Each answer shows how the check against the evidence ended. A missing or incomplete source is named, not
  shown as zero.
- Citations open the page of the record they name.
- Completed steps fold to one line. Failed or incomplete steps stay visible.
- These displays give no permission to read more, approve, or change anything.

## 1. Framing - what this is (and what it is not)

The chat is a way to ask about FDAI's records and to prepare a request. It isn't a second way to act, a
judge, or an open assistant for every topic. Notifications that FDAI sends by itself are covered in
[Channels and notifications](channels-and-notifications.md).

### 1.1 Vocabulary added to the shared glossary

- **operator-console** - the older contract name for this capability. The product name is FDAI Console.
- **narrator** - the model that writes the answer. It translates; it never decides.
- **operator-conversation** - the questions and answers of one person in one session.
- **console-tool** - a read that the chat may use. In Rust these are fixed statements, not a catalog.

## 2. Three-layer architecture

![2. Three-layer architecture. The main stages are CLI REPL, Teams (pull), Slack (pull), Web chat (Console SPA), Narrator (LLM)\nT1 translation default\nT2 translation escalation, Intent classify\n(read | simulate | approve | breakglass), RBAC gate\n(per-tool role floor), Verifier re-check\n(no auto-execute), Session state\n(audit-log-backed), ControlLoop, RuleIndex / T0Engine, QualityGate.](../../diagrams/generated/fdai-operator-console-01.en.svg)

The picture shows the design. In Rust it works like this:

- **Channel:** the web page and Slack pass one question and show one answer. The picture also shows a
  command line and Teams; neither chat exists.
- **Preparation:** `console_rs/src/domains/chat/` checks the person and the limits, reads the records, and
  saves the turn. The Operator service writes and checks the answer.
- **Records:** PostgreSQL holds what the agents and observers recorded. The chat adds no judgment of its
  own.

### 2.1 Module map

See [Module map and boundaries](operator-console-module-map.md).

## 3. Tool catalog

The planned tool catalog is in [Tool catalog](operator-console-tool-catalog.md). The Rust chat doesn't
use it.

## 4-6. Runtime model (Narrator, DI seams, session model)

See [Session and model](operator-console-runtime-model.md).

### 6. Session model + memory

See [Session model and memory](operator-console-runtime-model.md#6-session-model--memory).

## 7. Safety invariants (chat does not weaken them)

The safeguards from [the coding conventions](../../../.github/instructions/coding-conventions.instructions.md#safety)
apply unchanged, because chat has no path of its own to a change.

### 7.1 The seven existing safeguards

A change that began in chat goes through the same request, approval, and
[isolated executor](execution-backends.md) as every other change. There it needs a stop condition, a way
back, a limit on what it can affect, a dry run, a lock on the resource, a key against repeats, and an
audit entry.

### 7.2 Three chat-specific invariants

1. **Chat sends nothing by itself.** It fills in a form. The person checks and sends it, and the endpoint
   of that feature checks the role and the values again
   (`console_rs/src/domains/chat/planned_orders.rs`).
2. **Nobody approves their own request.** The person who asked for a change can't be its approver, whatever
   role they have.
3. **Emergency access is never given in chat.** The Console refuses to assign the BreakGlass role or to
   accept a request for it (`console_rs/src/domains/settings/part3_settings_iam_azure_groups_ge.rs`).

### 7.3 BreakGlass request receipt

**Not built.** There is no request that grants emergency access for a limited time, and no receipt for
one.

### 7.4 Human approval fall-through when the LLM proposes a write

A request such as "just fix it" gets an answer that says that nothing was changed, together with the form
for the change. When the form is sent, the change waits for another person.

The form offers only the actions that the executor can carry out on that resource. For anything else, such as
a restart, chat says that there is no such action and names the ones that exist.

### 7.5 Whether a change would be possible

Before anybody approves a change, chat says whether it would work and what stops it. The same check answers
questions such as "may FDAI create a VM here?".

| What is checked | Who reads it |
|-----------------|--------------|
| The rights of the identity that carries out changes, and deny assignments | The executor, for itself (`POST /internal/executor/permissions`) |
| Locks on the resource, on what contains it and, for a deletion, on what it contains | Core |
| Azure Policy, the region and the resource type, only for a new resource | Core |
| Whether FDAI has an action for it, its shadow mode and the switch that stops every change | Core |

`POST /internal/change/judge` on Core puts these together
(`services_rs/core-control-plane/src/azure_inventory_observer/change_judgment.rs`). It changes nothing.

- **The result is possible, not possible, or unknown.** A check that couldn't be read makes it unknown at
  best, never possible.
- **Azure Policy isn't checked for a change or a deletion of an existing resource.** Chat says so. For a new
  resource, only its type and region are checked, so its detailed settings can still be refused.
- **FDAI can't create or delete a resource.** Chat still names the locks, policies and the usual role that
  matter for it.
- **It isn't about the person who asks.** What a person may do depends on their own role in the Console.

## 8. Channel integration (push vs pull)

| Channel | Messages from FDAI | Chat with FDAI |
|---------|--------------------|----------------|
| Web Console | Alerts and approvals on their pages | Built |
| Slack | Built | Built: messages and the `/fdai` command. Buttons can acknowledge or snooze an alert, not approve. |
| Teams | See [Channels and notifications](channels-and-notifications.md) | Not built |
| E-mail | See [Channels and notifications](channels-and-notifications.md) | Not planned |
| Command line | none | Not built |

A Slack sender must be in the configured map from Slack users to FDAI people
(`FDAI_SLACK_PRINCIPAL_MAP_JSON`). A sender who isn't in the map gets no answer. Web requests to Slack
endpoints need a valid signature. People approve only in the Console: a click on an approval button in Slack
records nothing and gets the answer to decide in the Console
(`services_rs/operator-service/src/slack_bidirectional_gateway.rs`).

**Not built.** Pairing a new sender with a code, and linking the accounts that one person has in two
channels.

### 8.1 Separate channel configuration

[`config/notifications-matrix.yaml`](../../../config/notifications-matrix.yaml) concerns only messages that
FDAI sends, and no Rust service reads it today. The settings of the chat channels are separate, so turning
on alerts doesn't open a chat.

## 9. Growth model (catalog + operator memory)

The chat gets better in reviewed steps, not by training itself:

- A person can save notes for later answers.
- A person can turn a chat answer into a rule proposal, which follows the normal review.
- Each question leaves a record with what was read, how long it took, and how it ended. This shows where
  answers are weak.

**Not built.** Rules that are proposed because many people ask the same question.

## 10. Rollout reconciliation

| Part | State in Rust |
|------|---------------|
| Web chat with evidence, check, saved sessions, and notes | Built |
| Slack chat | Built; a workspace has to be connected |
| Approval in Slack or Teams | Not built; people approve in the Console |
| Teams chat and command line chat | Not built |
| Tool catalog with roles | Not built |
| Temporary emergency access | Not built |

Whether a deployed Console has these parts working is a separate question. This table comes from reading
the source.

## 11. Testability

The chat has tests in `console_rs/src/domains/chat_tests/` and beside its modules, and the claim check has
tests in `crates/core/fdai-domain-core/src/conversation_grounding/tests.rs`. They weren't run for this
correction.

## 12. Failure modes

- **No model:** the Console answers from the records it has and says that the model didn't answer.
- **The model has too many requests:** the Operator service waits up to eight seconds, for the time that Azure
  names, and the person sees that it waits. When the wait is longer, the Console shows the records and says
  why. Other questions don't call the model until the time is over.
- **The answer breaks off:** text without an end mark is never shown as a complete answer.
- **Log lines can't be read:** `POST /internal/log/lines` on Core reads the error lines of applications from
  Log Analytics with one fixed query, within about five seconds. Workspaces that didn't answer are counted,
  and the answer never presents them as zero.
- **What stops a change can't be read:** the answer says that it is unknown. It is never told as allowed.
- **The answer fails the check twice:** a fixed text with the verified facts replaces it.
- **The database doesn't answer:** the value is reported as not measured.
- **Too many answers at once:** the next request gets `429`.
- **The page closes:** the answer is still finished and saved.

Several Consoles can share one database. The item that a conversation is about, the request limit, and the
result of an attached file then pass through it with an end time (`console_rs/src/repos/chat/shared_state.rs`).
Saved conversations stay until a person deletes them, unless `FDAI_CHAT_RETENTION_DAYS` is set on the settings
page. It has no default.

## 13. Data + wire contracts

- [Wire contracts](operator-console-wire-contracts.md) - data shapes of the Console and Operator routes.
- [View snapshot](operator-console-view-snapshot.md) - what a page sends with a question, and the Live page.
- [Incident roster](operator-console-incident-roster.md) - the incident list and what a person can decide.

## 14. MCP delivery and managed catalog

The Console contains an MCP server at `/mcp/v1` and an agent-to-agent endpoint at `/a2a/v1`
(`console_rs/src/domains/agent_gateway/`). It is part of the Labs menu.

- **Read tools** are on by default: overview, resources, incidents, root cause, audit, advice, and
  documents.
- **Draft tools**, such as proposing an incident, are off by default. They create a draft or a request that
  a person has to approve.
- **Refused tools:** approving, granting a role, promoting a policy, running an action, and injecting a
  fault are listed but always refused.
- A caller must be verified and on the allow list. Each call leaves an audit event.

FDAI doesn't use other MCP servers as tools. A catalog of outside servers, with installing, checking, and
turning them off, is a design that isn't built. The Azure MCP client of the Python version is gone.

## 15. Decision status

- **Prompts** of the chat are part of the Rust code. No Rust service reads the catalog in
  `rule-catalog/prompts/`.
- **Personal notes** are kept for each person.
- **Emergency access** stays open. A design needs an approver who isn't the requester, and an end time that
  is checked before every use.

## 16. Further reading

- [Action ontology](../decisioning/action-ontology.md) - the types of action that a form can ask for.
- [Execution model](../decisioning/execution-model.md) - who decides whether an action needs approval.
- [User RBAC and identity](user-rbac-and-identity.md) - the roles.
- [Security and identity](../architecture/security-and-identity.md) - no self-approval, and the executor's
  identity.
- [Prompt composition](../decisioning/prompt-composition.md) - how prompts are built.
- [Rule governance](../rules-and-detection/rule-governance.md) - how a proposal becomes a rule.
- [Project structure](../architecture/project-structure.md#module-boundaries) - where the source is.

## Related docs

| To learn about | Read |
|----------------|------|
| Delivery status and Live design | [Implementation ledger](../../roadmap-implementation/interfaces/operator-console.md), [Live metrics](live-cockpit-metrics.md), [Live and Audit presentation](live-audit-presentation.md) |
