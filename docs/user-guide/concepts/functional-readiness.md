---
title: FDAI Functional Readiness Assessment
description: What each of the 52 product functions does today, where it was seen running, and what is open.
---

# FDAI Functional Readiness Assessment

This assessment says how far each function of the [functional specification](functional-specification.md) is, what
proves it, and what is open. A function isn't ready because code for it exists. Somebody must also have seen it
work.

> **Basis:** 2026-12-27, the Rust code of this repository, and the checks on Azure in December 2026. The previous
> assessment described the Python code, which was removed on 2026-12-08, so its results no longer count.
> Reading the code changed no installation, and no test ran for this assessment.

**Overall:** <span class="fdai-readiness-badge" data-readiness="ready">Ready 1/52</span> <span class="fdai-readiness-badge" data-readiness="partial">Partial 50/52</span> <span class="fdai-readiness-badge" data-readiness="blocked">Blocked 0/52</span> <span class="fdai-readiness-badge" data-readiness="planned">Planned 1/52</span> <span class="fdai-readiness-badge" data-readiness="not-assessed">Not assessed 0/52</span>

These numbers count functions. They say nothing about the health of your installation.

## How to read the tables

| Column | Meaning |
|--------|---------|
| **Status** | Defined in [Readiness states](functional-specification.md#readiness-states). *Ready* needs the working code, an observation, and no required work left. |
| **What works** | What the present code does, with the main source file |
| **Seen running** | *Azure* means a real installation or real resources. *Local* means a running local installation. *Tests only* means that only automated tests ran it. |
| **Open** | What is missing before the function is ready |

Three facts apply to all functions that change something:

- **A person approves every real change.** Another person than the one who asked has to agree.
- **Real changes are off.** Each action type stays in shadow until an Owner turns it on.
- **A description isn't a function.** FDAI evaluates 114 of about 8,635 catalog rules and performs 16 actions. The
  rest of the catalog is reference material.

## F01. Operating environment

| Function | Status | What works, with evidence | Seen running | Open |
|---|---|---|---|---|
| <span id="f01-1">F01.1</span> | <span class="fdai-readiness-badge" data-readiness="partial">Partial</span> | Core discovers the subscriptions that its identity can read, and the Console shows the progress of each. [`discovery_progress.rs`](../../../services_rs/core-control-plane/src/azure_inventory_observer/discovery_progress.rs) | Azure and local, 2026-12-27 | A subscription without permission, and more than 50 subscriptions. |
| <span id="f01-2">F01.2</span> | <span class="fdai-readiness-badge" data-readiness="partial">Partial</span> | An Owner sets service objectives, response times, budgets, backup age, and recovery time. Changes read limits for impact. [`objectives.rs`](../../../services_rs/core-control-plane/src/agent_runtime/agents/objectives.rs) | Not verified on a deployment | Alerts and incidents name a maintenance period and the work in progress. A maintenance period doesn't hold back alerts or allow a change. |
| <span id="f01-3">F01.3</span> | <span class="fdai-readiness-badge" data-readiness="partial">Partial</span> | An Approver or Owner sets the steward of each agent. The assignment grants no right. [`part1_pantheonagentmeta.rs`](../../../console_rs/src/domains/agents/part1_pantheonagentmeta.rs) | Not verified on a deployment | No agent reads the assignment, so nobody is told when a steward is missing. |

## F02. Resources and relationships

| Function | Status | What works, with evidence | Seen running | Open |
|---|---|---|---|---|
| <span id="f02-1">F02.1</span> | <span class="fdai-readiness-badge" data-readiness="ready">Ready</span> | Core reads all resources of a subscription, keeps them current, and marks what disappeared. [`mod.rs`](../../../services_rs/core-control-plane/src/azure_inventory_observer/mod.rs) | Azure, [compared with Azure data on 2026-12-27](https://github.com/dotnetpower/fdai/issues/3525) | None for one installation with a few subscriptions. A stopped AKS cluster wasn't seen. |
| <span id="f02-2">F02.2</span> | <span class="fdai-readiness-badge" data-readiness="partial">Partial</span> | Links between resources come from Azure data, and attack paths use them. [FDAI Operating Ontology](../../../docs/roadmap/architecture/operating-ontology.md) | Azure, attack paths compared on 2026-12-27 | Which service or application a resource belongs to, when Azure doesn't say so. |
| <span id="f02-3">F02.3</span> | <span class="fdai-readiness-badge" data-readiness="partial">Partial</span> | PostgreSQL keeps earlier states and tells a missing resource from one that wasn't read. [`temporal_causal_worker.rs`](../../../services_rs/core-control-plane/src/temporal_causal_worker.rs) | Not verified on a deployment | How far back the history goes on a real installation, and its restore. |

## F03. Observation, prevention, and forecasts

| Function | Status | What works, with evidence | Seen running | Open |
|---|---|---|---|---|
| <span id="f03-1">F03.1</span> | <span class="fdai-readiness-badge" data-readiness="partial">Partial</span> | Collectors read metrics, logs, resource health, and Kubernetes. A gap is shown as not measured. Core reports certificates, secrets, and keys before they end. [`telemetry_series_collector.rs`](../../../services_rs/core-control-plane/src/telemetry_series_collector.rs) | AKS observer in Azure, 2026-12-27 | The other collectors on one installation, with measured coverage. |
| <span id="f03-2">F03.2</span> | <span class="fdai-readiness-badge" data-readiness="partial">Partial</span> | Heimdall compares errors, availability, and response times with the objective of an Owner and reports fast use of the budget. [`objectives.rs`](../../../services_rs/core-control-plane/src/agent_runtime/agents/objectives.rs) | Tests only | A real service with an objective, and objectives for delay. |
| <span id="f03-3">F03.3</span> | <span class="fdai-readiness-badge" data-readiness="partial">Partial</span> | Freyr sees growing load, proposes a new size, and Thor can change the instance count. [`domain.rs`](../../../services_rs/core-control-plane/src/agent_runtime/agents/domain.rs) | Azure, instance counts of a scale set and a plan, December 2026 | The forecast on real load, and regional quotas. |
| <span id="f03-4">F03.4</span> | <span class="fdai-readiness-badge" data-readiness="partial">Partial</span> | Core names each resource that lacks discovery, telemetry, a rule, or an action. Repeated alerts are grouped. [`readiness.rs`](../../../services_rs/core-control-plane/src/agent_runtime/agents/readiness.rs) | Tests only | A measured share of false alerts. FDAI evaluates 114 of about 8,635 catalog rules. |

## F04. Incidents

| Function | Status | What works, with evidence | Seen running | Open |
|---|---|---|---|---|
| <span id="f04-1">F04.1</span> | <span class="fdai-readiness-badge" data-readiness="partial">Partial</span> | Strong evidence or a person opens an incident. Every step is stored with an audit entry. [`incident_promotion.rs`](../../../services_rs/core-control-plane/src/pantheon_control_loop/incident_promotion.rs) | Local | A live Azure outage. A development exception has no reader. |
| <span id="f04-2">F04.2</span> | <span class="fdai-readiness-badge" data-readiness="partial">Partial</span> | Agents and people see measured causes and earlier fixes. The Console shows the chain of causes. [`background.rs`](../../../services_rs/core-control-plane/src/agent_runtime/agents/background.rs) | Tests only | How often the named cause is right. |
| <span id="f04-3">F04.3</span> | <span class="fdai-readiness-badge" data-readiness="partial">Partial</span> | A service incident ends only after a verified change. An operator can request a change from the incident. [`incident_recovery.rs`](../../../services_rs/core-control-plane/src/pantheon_control_loop/incident_recovery.rs) | Tests only | One incident from the request to the observed effect in Azure. The delivery of a shared incident to a real channel. |

## F05. Resilience and recovery

| Function | Status | What works, with evidence | Seen running | Open |
|---|---|---|---|---|
| <span id="f05-1">F05.1</span> | <span class="fdai-readiness-badge" data-readiness="partial">Partial</span> | Heimdall reports a backup that is older than its Owner accepts. [`recovery_points.rs`](../../../services_rs/core-control-plane/src/agent_runtime/agents/recovery_points.rs) | Not verified on a deployment | Nothing restores a backup or measures the time of a restore. |
| <span id="f05-2">F05.2</span> | <span class="fdai-readiness-badge" data-readiness="partial">Partial</span> | After an approval, the executor moves a PostgreSQL server to its other zone. [`change.rs`](../../../crates/core/fdai-agents/src/change.rs) | Azure, December 2026 | Restore drills don't exist. No way back, no measured time, and no second region. |
| <span id="f05-3">F05.3</span> | <span class="fdai-readiness-badge" data-readiness="partial">Partial</span> | Loki proposes a drill on resources whose owner tagged them. One instance is removed and comes back. [`domain.rs`](../../../services_rs/core-control-plane/src/agent_runtime/agents/domain.rs) | Azure, 2026-12-26 | Other kinds of failure, and stop conditions that measure the effect on users. |

## F06. Changes and architecture

| Function | Status | What works, with evidence | Seen running | Open |
|---|---|---|---|---|
| <span id="f06-1">F06.1</span> | <span class="fdai-readiness-badge" data-readiness="partial">Partial</span> | The Console stores change requests, a calendar, and rules, and judges a planned change. [`changes.rs`](../../../console_rs/src/domains/changes.rs) | Not verified on a deployment | During a freeze, and while a person works on the resource, Thor waits for an Owner. The other results of the judgment don't stop Thor. |
| <span id="f06-2">F06.2</span> | <span class="fdai-readiness-badge" data-readiness="partial">Partial</span> | Core evaluates 114 rules, and Forseti judges each finding with the risk table. [`forseti.rs`](../../../services_rs/core-control-plane/src/agent_runtime/agents/forseti.rs) | Azure | The other catalog rules are reference material. No comparison with Terraform state. |
| <span id="f06-3">F06.3</span> | <span class="fdai-readiness-badge" data-readiness="partial">Partial</span> | A command checks the evidence of an architecture review. [`arb_and_arch.rs`](../../../tools_rs/fdai-deployment-cli/src/ops/arb_and_arch.rs) | Local, 2026-12-27 | No CI job runs it, and no process carries a review from step to step. |

## F07. Cost governance

| Function | Status | What works, with evidence | Seen running | Open |
|---|---|---|---|---|
| <span id="f07-1">F07.1</span> | <span class="fdai-readiness-badge" data-readiness="partial">Partial</span> | Core reads the daily cost of each resource from Azure. [`cost_collection.rs`](../../../services_rs/core-control-plane/src/cost_collection.rs) | Query only, against Azure | The collector never ran on a deployment. No split by team. |
| <span id="f07-2">F07.2</span> | <span class="fdai-readiness-badge" data-readiness="partial">Partial</span> | An Owner sets a monthly budget, and Njord reports a cost that heads beyond it. [`domain.rs`](../../../services_rs/core-control-plane/src/agent_runtime/agents/domain.rs) | Tests only | Real cost data, and the error of the forecast. |
| <span id="f07-3">F07.3</span> | <span class="fdai-readiness-badge" data-readiness="partial">Partial</span> | A proposal shows what a change does to the monthly cost. [`cost.rs`](../../../services_rs/core-control-plane/src/agent_runtime/agents/cost.rs) | Tests only | Savings on real data, with the risk for the service. |
| <span id="f07-4">F07.4</span> | <span class="fdai-readiness-badge" data-readiness="planned">Planned</span> | The definition of a realized saving exists. No Rust code compares the bill before and after a change. [Goals and Metrics](../../../docs/roadmap/architecture/goals-and-metrics.md) | - | The whole function. |

## F08. Actions and workflows

| Function | Status | What works, with evidence | Seen running | Open |
|---|---|---|---|---|
| <span id="f08-1">F08.1</span> | <span class="fdai-readiness-badge" data-readiness="partial">Partial</span> | The catalog describes each action, its risk, and its way back. The executor knows 16 of them. [`README.md`](../../../rule-catalog/action-types/README.md) | Azure, December 2026 | Other actions are descriptions only, and a request for them is refused. |
| <span id="f08-2">F08.2</span> | <span class="fdai-readiness-badge" data-readiness="partial">Partial</span> | Specialists for cost, capacity, and resilience give their view, and Odin decides between them. [`domain.rs`](../../../services_rs/core-control-plane/src/agent_runtime/agents/domain.rs) | Tests only | A comparison of the plans with what operators choose. |
| <span id="f08-3">F08.3</span> | <span class="fdai-readiness-badge" data-readiness="partial">Partial</span> | Findings, signals, people, and schedules start work. A stored Python task runs on a schedule after an approval of each run. [`tasks.rs`](../../../services_rs/core-control-plane/src/agent_runtime/tasks.rs) | Python task in Azure, December 2026 | Workflows with several steps have no runner. |
| <span id="f08-4">F08.4</span> | <span class="fdai-readiness-badge" data-readiness="partial">Partial</span> | Thor checks the safeguards, makes a dry run, asks a person, and changes. Heimdall checks the effect, and Vidar undoes. [`thor.rs`](../../../services_rs/core-control-plane/src/agent_runtime/agents/thor.rs) | Azure, December 2026, before the present safeguards | The present safeguards never ran in Azure. No action type has evidence for promotion. |

## F09. Operator investigation and collaboration

| Function | Status | What works, with evidence | Seen running | Open |
|---|---|---|---|---|
| <span id="f09-1">F09.1</span> | <span class="fdai-readiness-badge" data-readiness="partial">Partial</span> | Chat answers from stored data, names its sources, and prepares forms for changes. [`turn_record.rs`](../../../console_rs/src/domains/chat/turn_record.rs) | Local, 2026-12-27 | A deployed Console, and how long a chat is kept. |
| <span id="f09-2">F09.2</span> | <span class="fdai-readiness-badge" data-readiness="partial">Partial</span> | Agents discuss a finding in the background, and people can join. A person starts an investigation that goes on in the background and leaves its answer in a list. [`background_tasks.rs`](../../../console_rs/src/repos/operations/background_tasks.rs) | Tests only | A restart of the Console ends a running investigation. |
| <span id="f09-3">F09.3</span> | <span class="fdai-readiness-badge" data-readiness="partial">Partial</span> | Alerts go to the Console, webhooks, Slack, Teams, and mail. Repeats are grouped. A real change that waits for approval is announced, and once more before its request ends. [`operational_alert_dispatcher.rs`](../../../services_rs/core-control-plane/src/operational_alert_dispatcher.rs) | Test mail from a deployment, December 2026 | An alert that reached its receiver on a deployment. No on-call schedule. |
| <span id="f09-4">F09.4</span> | <span class="fdai-readiness-badge" data-readiness="partial">Partial</span> | Stewards hand over an agent, and chats stay with the person. [`part1_pantheonagentmeta.rs`](../../../console_rs/src/domains/agents/part1_pantheonagentmeta.rs) | Not verified on a deployment | A summary of open work for the next person. |

## F10. Knowledge and rules

| Function | Status | What works, with evidence | Seen running | Open |
|---|---|---|---|---|
| <span id="f10-1">F10.1</span> | <span class="fdai-readiness-badge" data-readiness="partial">Partial</span> | The Console reads a document, also a scan, and stores its text and versions. [`document_upload_parser.rs`](../../../console_rs/src/repos/governance/document_upload_parser.rs) | Local | A document from upload to deletion on a deployment. |
| <span id="f10-2">F10.2</span> | <span class="fdai-readiness-badge" data-readiness="partial">Partial</span> | Search finds stored text and shows its source and version. [`catalog_documents.rs`](../../../console_rs/src/repos/governance/catalog_documents.rs) | Local | Search compares words, not meaning. No measured quality. |
| <span id="f10-3">F10.3</span> | <span class="fdai-readiness-badge" data-readiness="partial">Partial</span> | People turn rules on and off, register candidates, activate them after a second person checks, and have a rule checked again after a fix. [`rule.rs`](../../../crates/core/fdai-agents/src/rule.rs) | Local | An exemption needs one person only. |
| <span id="f10-4">F10.4</span> | <span class="fdai-readiness-badge" data-readiness="partial">Partial</span> | A document becomes a draft of causes and rules, which stays inactive until a person acts. [`document_causal_distiller.rs`](../../../console_rs/src/repos/governance/document_causal_distiller.rs) | Local | A check of the draft against facts, and the withdrawal of a source. |

## F11. Evaluation, learning, and promotion

| Function | Status | What works, with evidence | Seen running | Open |
|---|---|---|---|---|
| <span id="f11-1">F11.1</span> | <span class="fdai-readiness-badge" data-readiness="partial">Partial</span> | Muninn stores each closed case, and Norns learns from approvals and refusals. [`learning.rs`](../../../services_rs/core-control-plane/src/agent_runtime/agents/learning.rs) | Tests only | Cases of a real environment. Feedback on chat answers is stored, but nothing learns from it. |
| <span id="f11-2">F11.2</span> | <span class="fdai-readiness-badge" data-readiness="partial">Partial</span> | Mimir judges earlier cases again with a drafted rule. An operator can try a question with the what-if control. [`learning.rs`](../../../services_rs/core-control-plane/src/agent_runtime/agents/learning.rs) | Tests only | A fixed set of cases that every release repeats. |
| <span id="f11-3">F11.3</span> | <span class="fdai-readiness-badge" data-readiness="partial">Partial</span> | Core counts the evidence of each action type. An Owner turns real changes on or off. [`promotion.rs`](../../../crates/core/fdai-agents/src/promotion.rs) | Tests only | No environment has collected the evidence: 100 cases, no error, 30 days. |

## F12. Authority, evidence, and service health

| Function | Status | What works, with evidence | Seen running | Open |
|---|---|---|---|---|
| <span id="f12-1">F12.1</span> | <span class="fdai-readiness-badge" data-readiness="partial">Partial</span> | Entra sign-in, four roles, and an approval by another person. [`auth.rs`](../../../crates/adapters/fdai-http-runtime/src/auth.rs) | Azure, approval round trip on 2026-12-25 | A role saved in the Console limits a person but can't raise one. AKS has no browser sign-in. |
| <span id="f12-2">F12.2</span> | <span class="fdai-readiness-badge" data-readiness="partial">Partial</span> | The risk table, the emergency stop, and the read-only policy decide before every change. [`risk.rs`](../../../crates/core/fdai-agents/src/risk.rs) | Tests only | A measured test of the emergency stop on a deployment. |
| <span id="f12-3">F12.3</span> | <span class="fdai-readiness-badge" data-readiness="partial">Partial</span> | Decisions and changes form a chain of hashes. Saga computes them again every hour and reports an entry that was changed or removed. Retention and legal hold exist for cases. [`saga.rs`](../../../services_rs/core-control-plane/src/agent_runtime/agents/saga.rs) | Azure | All services use one database account, so somebody with that account can also change what Saga remembers. |
| <span id="f12-4">F12.4</span> | <span class="fdai-readiness-badge" data-readiness="partial">Partial</span> | Core checks itself, watches each agent, and tries failed events again. [`startup_readiness.rs`](../../../services_rs/core-control-plane/src/startup_readiness.rs) | Azure | `/readyz` answers without a database. No alert when the synthetic check fails. |

## F13. Evidence views and reporting

| Function | Status | What works, with evidence | Seen running | Open |
|---|---|---|---|---|
| <span id="f13-1">F13.1</span> | <span class="fdai-readiness-badge" data-readiness="partial">Partial</span> | The Console shows stored data for each menu and says when a value isn't measured. [`console-menu-catalog.json`](../../../config/console-menu-catalog.json) | Azure and local, December 2026 | Some figures of the code-security page are constants, and some lists have no source. |
| <span id="f13-2">F13.2</span> | <span class="fdai-readiness-badge" data-readiness="partial">Partial</span> | The Console writes PDF and Excel reports and sends them on a schedule. [`report_schedules.rs`](../../../console_rs/src/domains/evidence/report_schedules.rs) | Local | A scheduled report from a deployment to its receiver. |
| <span id="f13-3">F13.3</span> | <span class="fdai-readiness-badge" data-readiness="partial">Partial</span> | Odin sums up each week what the agents did and how well it worked. [`review.rs`](../../../services_rs/core-control-plane/src/agent_runtime/agents/review.rs) | Tests only | A baseline to compare with, and results from a real environment. |

## F14. Installation, configuration, and extensions

| Function | Status | What works, with evidence | Seen running | Open |
|---|---|---|---|---|
| <span id="f14-1">F14.1</span> | <span class="fdai-readiness-badge" data-readiness="partial">Partial</span> | A wizard and a script install FDAI on Container Apps or AKS, also in a private network. [`deploy-console-azure.sh`](../../../scripts/deployment/azure/deploy-console-azure.sh) | Azure, private installation on 2026-12-27 | AKS without a sign-in of its own, and an installation by somebody who doesn't develop FDAI. |
| <span id="f14-2">F14.2</span> | <span class="fdai-readiness-badge" data-readiness="partial">Partial</span> | A release updates an installation and returns to the earlier image when it fails. [`update-console-azure.sh`](../../../scripts/deployment/azure/update-console-azure.sh) | Azure, December 2026 | No package for an installation without internet can be built or installed. |
| <span id="f14-3">F14.3</span> | <span class="fdai-readiness-badge" data-readiness="partial">Partial</span> | The Console shows each setting with its source, and an Owner changes it. [`runtime-settings-catalog.json`](../../../config/runtime-settings-catalog.json) | Local | A change of edition on a deployment. |
| <span id="f14-4">F14.4</span> | <span class="fdai-readiness-badge" data-readiness="partial">Partial</span> | Other tools read FDAI over MCP and A2A, with pinned descriptions of the tools. [`mod.rs`](../../../console_rs/src/domains/agent_gateway/mod.rs) | Tests only | The four add-on packages are empty shells. Nothing installs an extension. |

## F15. Code security

| Function | Status | What works, with evidence | Seen running | Open |
|---|---|---|---|---|
| <span id="f15-1">F15.1</span> | <span class="fdai-readiness-badge" data-readiness="partial">Partial</span> | The Console scans registered repositories on a schedule and imports results of other scanners. [`scan_schedule.rs`](../../../console_rs/src/repos/code_security_enterprise/scan_schedule.rs) | Local, 2026-12-26 | A deployed Console that scans. |
| <span id="f15-2">F15.2</span> | <span class="fdai-readiness-badge" data-readiness="partial">Partial</span> | Findings show known exploits, the affected package, and the state that a person set. [`code_security_api.rs`](../../../console_rs/src/domains/operations/code_security_api.rs) | Local, 2026-12-26 | Coverage figures are constants. The use of a package at run time isn't known. |
| <span id="f15-3">F15.3</span> | <span class="fdai-readiness-badge" data-readiness="partial">Partial</span> | A download describes the fix of a finding for a developer. [`code_security_api.rs`](../../../console_rs/src/domains/operations/code_security_api.rs) | Local, 2026-12-26 | FDAI opens no pull request and doesn't confirm that a fix was merged. |

## Next steps

- Required work for F10 to F15 is in the [readiness backlog](functional-readiness-backlog.md).
- Change a status only after somebody saw the function work. Write the date and the place in this document, and
  update the backlog and the functional specification in the same change.

## Related docs

| To learn about | Read |
|----------------|------|
| What each function has to do | [Functional specification](functional-specification.md) |
| How to check an installation | [Operating and Verification](../../roadmap/operations/operating-and-verification.md) |
| Changes that ran in Azure | [Agent Workflows](../../roadmap/agents/agent-workflows.md) |
| How shadow becomes real | [Shadow, then enforce](shadow-then-enforce.md) |
