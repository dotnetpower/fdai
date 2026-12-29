---
title: Agent Workflows
---

# Agent Workflows

This document describes thirteen flows in which several agents work together. For each flow it says
what starts it, what runs today, what FDAI leaves out on purpose, and which tests cover it. Every flow
starts in shadow, which means that it changes nothing in Azure.

> **Scope:** the workflows are customer-agnostic. Concrete resource names
> in examples are placeholders
> ([generic-scope.instructions.md](../../../.github/instructions/generic-scope.instructions.md)).
>
> **Contract:** every step is an event on a topic with one owner
> (see [agent-pantheon.md § 6.1](agent-pantheon.md#61-typed-port)). No agent calls another one. Every
> approval goes through Var, and Saga records every step.
>
> **Process workflows are something else.** The files under
> [`rule-catalog/workflows/`](../../../rule-catalog/workflows) are processes that the process engine
> runs. `predictive-scale` and the optional `cost-aware-remediation` package share an id with a flow of
> this document. The other eleven flows exist only in the code of the agents.
> [process-automation.md](../decisioning/process-automation.md) describes the process engine.

## Implementation status

### Implementation scope

The 15 agents run these flows in the Rust runtime, in shadow by default. The tests are in
[`agent_runtime/tests.rs`](../../../services_rs/core-control-plane/src/agent_runtime/tests.rs) and run against a real PostgreSQL. On 2026-12-25,
temporary installations on Azure Container Apps and on AKS ran approved changes, undo, a failover, and flow 12. The table
*Real changes in Azure* lists what they proved. *Implemented* means that the flow does everything that this
design asks for. Each section also names what is out of scope and why.

| Flow | State | Test |
|------|-------|------|
| 1. Cost-aware fix | implemented | `an_approval_shows_the_values_and_the_price_of_a_change` |
| 2. Predictive scale | implemented | `a_change_that_takes_long_is_continued_and_never_starts_over` |
| 3. DR drill orchestration | implemented | `a_drill_restores_the_resource_and_counts_its_problems` |
| 4. Override -> Discovery | implemented | `refusals_teach_the_agents_and_an_activated_rule_changes_the_next_judgment` |
| 5. Security escalation | implemented | `security_events_of_one_person_become_one_message_with_a_counter` |
| 6. Handoff -> Capability | implemented | `an_owner_gives_a_drafted_rule_its_action_and_the_agents_use_it` |
| 7. Agent health degradation | implemented | `an_agent_that_gets_slower_than_usual_is_reported` |
| 8. Judgment coherence audit | implemented | `forseti_repeats_its_judgments_and_reports_a_difference` |
| 9. Rollback rehearsal | implemented | `once_a_month_a_real_undo_is_rehearsed_where_the_owner_allows_it` |
| 10. Retrospective what-if | implemented | `an_owner_gives_a_drafted_rule_its_action_and_the_agents_use_it` |
| 11. Operational readiness handoff | implemented | `a_handover_tag_asks_once_and_the_review_names_wide_rights_and_missing_backups` |
| 12. Scheduled governed Python task | implemented | `a_schedule_runs_a_stored_task_after_a_person_approves_each_run` |
| 13. Detection readiness assurance | implemented | `a_resource_that_nobody_measures_or_judges_needs_a_person` |

| Area | State | Notes |
|------|-------|-------|
| Real changes in Azure | partial | The isolated executor changes and restores tags, settings of storage accounts, key vaults, databases, caches, container registries, and network security groups, the identity and power of virtual machines, and the instance count of scale sets and App Service plans. It also runs stored Python tasks, which nothing can undo. Every action starts in shadow. The next table lists what ran in Azure. |
| Measured promotion gates | not-started | No operating environment has produced the shadow durations or KPI baselines in this document. |
| Promotion verdicts | not-started | The verdict file of the removed Python runtime was deleted. No Rust program writes a new one. |
| Sequence diagrams | stale | They show the designed messages. The topic table in [agent-pantheon.md](agent-pantheon.md#61-typed-port) shows the real ones. |

**Real changes in Azure, checked on 2026-12-25 and 2026-12-26.** *Confirmed* means that Heimdall read the new value back from Azure.
*Undone* means that Vidar restored the old value. Except for the drill, the undo ran because the check pretended that the
change had no effect.

| Change | Confirmed | Undone | Role that the executor needs |
|--------|-----------|--------|------------------------------|
| Tag | yes | yes | Tag Contributor |
| Blob soft delete, blob versioning, HTTPS only | yes | blob soft delete | Storage Account Contributor |
| Public blob access, shared key access | no | no | Storage Account Contributor |
| Key Vault access through Azure RBAC | yes | no | Key Vault Contributor and Role Based Access Control Administrator |
| Key Vault public network access | no | no | Key Vault Contributor |
| Stop and start a virtual machine | yes | stop | Virtual Machine Contributor |
| Instance count of a scale set | yes | yes | Virtual Machine Contributor |
| Instance count of an App Service plan | yes | no | Web Plan Contributor |
| PostgreSQL backup days | yes | yes | Contributor on the server |
| PostgreSQL failover to the other zone | yes | not possible | Contributor on the server |
| Drill that removes one instance of a scale set, checked on 2026-12-26 | yes | yes, by itself after 10 minutes | Virtual Machine Contributor |
| Python task on a Linux virtual machine | exit codes 0 and 3 | not possible | Virtual Machine Contributor |
| SSH that a network security group opens to the internet. RDP uses the same code. | yes | yes | Network Contributor |
| Public network access of a PostgreSQL server or container registry, only with an approved private endpoint | yes | yes | Contributor on the resource |
| Public network access of a storage account, SQL server, or Cosmos DB account, only with an approved private endpoint | no | no | Storage Account Contributor, SQL Server Contributor, or DocumentDB Account Contributor |
| Public network access of a Redis cache, only with an approved private endpoint | not run | not run | Redis Cache Contributor |
| PostgreSQL accepts only encrypted connections | yes | yes | Contributor on the server |
| Transparent data encryption of a SQL database | yes | yes | SQL Security Manager, and Reader on the resource group for the reason of a failure |
| System-assigned identity of a virtual machine that has none | yes | yes | Virtual Machine Contributor |
| Restart of a virtual machine, a web app or a container app, and one replica more or fewer of a container app | not run | restart not possible, replicas not run | Virtual Machine Contributor, Website Contributor, or Container Apps Contributor |

A *no* under *Confirmed* means that nothing was written, because a policy of the test tenant had already set the value. *Not run* means
that only tests with an imitation of Azure cover the change, because Azure no longer creates this kind of cache, or
because nobody has run it against Azure yet. The executor
refused to close a registry that had no approved private endpoint. Heimdall can't measure
what a Python task did, so its run ends as `unverified` when the exit code is 0 and as `failed` otherwise.

### Implementation history

| Date | State | Change | Evidence | Remaining |
|------|-------|--------|----------|-----------|
| 2026-12-27 | implemented | Ran the executors of the eight rules on AKS, with their undo. Fixed a request that Azure accepted and then gave up on: the executor had sent it again every 17 seconds and kept no reason. | `executor_gateway/tests.rs`; a temporary Azure installation | Collect the evidence for the promotion gates. |
| 2026-12-26 | implemented | A drill ends at once when its stop condition is met, and a drill without metrics proves nothing. A real change waits until its kind of undo was seen to work, and Loki proposes that test. | `agent_runtime/tests/safeguards.rs`; `executor_gateway/tests.rs` | Run a drill and the test of an undo in Azure with these checks. |
| 2026-12-26 | implemented | Finished the flows: similar cases and a discussion for signals without a rule, a weekly review, monthly budgets, two kinds of undo rehearsal, and raw metrics. Everything else is out of scope with a reason. | `agent_runtime/tests.rs` | Run the new parts in a deployed installation. |
| 2026-12-26 | implemented | Built executors for the findings of eight more curated rules: open SSH and RDP ports, public network access beside a private endpoint, encrypted PostgreSQL connections, SQL database encryption, and a missing machine identity. A change of a security group keeps every other rule. | `change.rs`; `open_port.rs`; `executor_gateway/tests.rs` | Run each of them once in Azure. |
| 2026-12-26 | implemented | Ran a requested drill to its end on AKS. A scale set went from two instances to one. After 10 minutes Vidar asked for the restore, Azure had two instances again within a minute, and the case was stored as succeeded. | A temporary Azure installation | Write the settings that a policy had already set, and collect the evidence for the promotion gates. |
| 2026-12-25 | implemented | Ran the remaining actions, undo, and a Python task on AKS. Fixed VM power calls without a length, lost refusal reasons, blob settings that were never confirmed, a two-minute retry limit, scheduled jobs that started a second Core, urgent questions behind a full approval list, and a requested drill that was never restored. | `agent_runtime/tests.rs`; `executor_gateway/tests.rs`; a temporary Azure installation | Write the settings that a policy had already set, run a drill to its end in Azure, and collect the evidence for the promotion gates. |
| 2026-12-25 | implemented | Built executors for settings, capacity, power, failover, and Python tasks, and the console controls. Connected flow 12. Checked a change, its observed effect, and its undo in Azure. | `agent_runtime/tests.rs`; three changes in a temporary Azure installation | Run the other actions in Azure, and collect the evidence for the promotion gates. |
| 2026-12-25 | implemented | Moved the 15 agents to the Rust runtime on the PostgreSQL event log and connected 12 of the 13 flows. The evidence in the earlier rows belongs to the removed Python runtime. | `agent_runtime/tests.rs` | Check in a deployed environment, and build executors for actions other than tags. |

### Remaining work

- [x] Connect all 13 flows in the Rust runtime.
- [x] Decide what is out of scope, with a reason in each section.
- [x] Run each executor once in Azure, except the one for Redis caches, which Azure no longer creates.
- [ ] Measure shadow days, accuracy, and the targets of section 14 in an operating environment.
- [ ] Replace the promotion verdicts and the sequence diagrams that still describe the Python runtime.

## 0. Workflow shape

Every section below has the same parts:

- **Purpose** - what the flow gives to the people who run the cloud.
- **Trigger** - the event or the time that starts it.
- **Runs today** - which agents take part and what they do. The code and its tests support every
  sentence.
- **Out of scope** - what FDAI leaves out on purpose, and why.
- **Tests** - the runtime tests that cover the flow.
- **Anti-scope** - what the flow must never do.

A flow adds no object type and no ActionType. It uses the catalog under `rule-catalog/action-types/`
and the object types under `rule-catalog/vocabulary/object-types/`. A flow that needs a new type
starts with an upstream document change.

## 1. Cost-aware fix

**Purpose.** Show what a fix costs before anybody approves it, so that nobody saves a little work
with a lot of compute.

**Trigger.** A finding, a signal, or a forecast leads to a proposed change.

**Runs today.** Njord, Forseti, Var, Thor, and Saga. Every verdict carries `cost_impact` with a
direction: `increase`, `decrease`, `none`, or `unknown`. For a change of size or count, Njord adds
the monthly amount from the public list prices, and the approval request shows it. If Njord saw a
cost peak in the same scope during the last 7 days, a change that raises cost needs a person.

An owner can also set a monthly budget for a scope in the console. Njord compares the cost of the
month with it every 6 hours and tells people once when it is used up, and once when the month will
exceed it at the current rate.

**Out of scope.** Discounts and reservations. They depend on the contract of the customer, so FDAI
shows the public list price and says `not_measured` when it knows no price.

![1. Cost-aware remediation. The main stages are object.drift {resource, delta}, typed query {proposed_action, target_resource}, cost_estimate {monthly_delta_usd, confidence}, verdict = auto|hil|deny + cost_annotation, object.verdict {risk_verdict, cost_annotation}, dispatch by risk_verdict, object.action-run {outcome, execution_audit_receipt}, attribution event (async).](../../diagrams/generated/fdai-agent-workflows-01.en.svg)

**Tests.** `a_scale_out_during_a_cost_peak_needs_a_person_and_shows_why`,
`an_approval_shows_the_values_and_the_price_of_a_change`, and
`a_budget_is_set_by_an_owner_and_reported_once_when_it_is_used_up`.

**Anti-scope.** A budget never blocks a change. It only tells people.

## 2. Predictive scale

**Purpose.** Add capacity before a resource is full, instead of after the first failures.

**Trigger.** Freyr's forecast says that a measured value reaches 90 percent within 72 hours.

**Runs today.** Freyr, Forseti, Odin, Var, Thor, Heimdall, and Saga. Freyr warns once and repeats the
warning once if nothing changed after 3 days. Forseti turns the forecast into an `ops.scale-out`
proposal, and Odin decides between opposed proposals for one resource. After approval, the isolated
executor adds one instance to a virtual machine scale set or an App Service plan, and Heimdall checks
the new count.

**Out of scope.** Changing the size of other resource types. Most of them need a restart or a
migration, and no safe undo exists for that. The forecast still reaches people.

![2. Predictive scale. The main stages are proposed_action {scale_out, target, size}, typed query {resource, recent_signals}, signal_confirm {leading_indicators, confidence}, cost_impact query, cost_estimate, arbitration_request {sre_intent, cost_block}, arbitration_response, verdict {scale_out, size}, dispatch (auto if under ceiling).](../../diagrams/generated/fdai-agent-workflows-02.en.svg)

**Tests.** `freyr_warns_before_a_disk_is_full_and_heimdall_settles_forecasts` and
`a_change_that_takes_long_is_continued_and_never_starts_over`.

**Anti-scope.** This doesn't replace the autoscale rules of the platform. They keep running.

## 3. DR drill orchestration

**Purpose.** Practice a failure on purpose, so that people know that detection and restore work
before a real incident.

**Trigger.** Loki proposes one drill a week. A person can also ask for one.

**Runs today.** Loki, Forseti, Var, Thor, Heimdall, Vidar, Norns, and Saga. Loki picks the resource
with the lowest resilience score. A person decides every drill. A real drill runs only on a resource
with the tag `fdai-drill: allowed`: it removes one instance of a scale set or an App Service plan, or
fails over a PostgreSQL server. Heimdall counts the problems during the drill, and Vidar restores the
resource after 10 minutes, a failover with a second failover. The drill ends at once when it goes too
far. [Lifecycle state machine](agent-pantheon.md#72-lifecycle-state-machine) says when. Without metrics
from the drill, it ends as `unverified` and doesn't change the resilience score.

**Out of scope.** Drills for other resource types and a drill of a whole region. A drill must end by
itself with a tested restore, and FDAI has none for these.

![3. DR drill orchestration. The main stages are proposed_action {dr_drill, scope, blast_radius}, verdict = hil (drills are always HIL), approval, verdict {execute_drill}, execute rollback / failover in shadow env, observe_request, observations, object.rollback {result, observations, recovery_time}, audit signal, compare to baseline, emit drift signal if MTTR degraded.](../../diagrams/generated/fdai-agent-workflows-03.en.svg)

**Tests.** `loki_proposes_one_drill_a_week_and_a_person_decides`,
`a_drill_restores_the_resource_and_counts_its_problems`,
`a_drill_that_a_person_asked_for_is_restored_too`,
`a_drill_ends_at_once_when_it_reaches_a_dependent_resource`,
`a_drill_ends_at_once_when_its_target_reaches_a_critical_level`, and
`a_drill_without_measurements_proves_no_resilience`.

**Anti-scope.** This is practice, not disaster recovery. A real failover starts from an incident.

## 4. Override -> Discovery

**Purpose.** Learn from people who refuse a proposal. Many refusals of one rule mean that the rule is
wrong, too wide, or misses an exception.

**Trigger.** Var records a decision of a person.

**Runs today.** Var, Muninn, Norns, Mimir, and Forseti. After at least five refusals of the same rule
and action, and if people refused at least 80 percent, Norns proposes to stop proposing it. Mimir
asks a person to activate the change, and the next judgment follows it. If a person refuses the
change, Norns waits for twice the evidence.

**Out of scope.** Nothing.

![4. Override -> Discovery. The main stages are object.approval {rule_id, override_signal}, signal (batched), rolling count per rule_id, threshold check, object.rule-candidate {rule_id, pattern, proposed_revision}, shadow evaluation on override cases.](../../diagrams/generated/fdai-agent-workflows-04.en.svg)

**Tests.** `refusals_teach_the_agents_and_an_activated_rule_changes_the_next_judgment`.

**Anti-scope.** The agents never change a rule by themselves.

## 5. Security escalation

**Purpose.** Tell people about suspicious access, once and with a counter instead of a flood of
messages.

**Trigger.** Huginn receives a signal about security, for example a refused access or a Defender
alert.

**Runs today.** Huginn, Forseti, Heimdall, Bragi, and Saga. A security event reaches people. Three
events of the same person within an hour become one critical anomaly. Repeated events of the same
person become one message with a counter, so no hourly limit is needed.

**Out of scope.** Nothing.

![5. Security escalation. The main stages are object.security-event {initiator, action, severity_hint}, audit, correlate with recent events (rolling window), classify severity: low|medium|high|critical, propose notify_admin_privilege_violation, verdict = auto (governance notification), audit (card sent), escalate {evidence}, page on-call security channel.](../../diagrams/generated/fdai-agent-workflows-05.en.svg)

**Tests.** `security_events_reach_a_person_and_a_burst_becomes_one_critical_anomaly` and
`security_events_of_one_person_become_one_message_with_a_counter`.

**Anti-scope.** This flow grants no rights and removes none.

## 6. Handoff -> Capability

**Purpose.** Turn a problem that the agents can't solve into a rule that they can use the next time.

**Trigger.** A signal without a safe action reaches people.

**Runs today.** Forseti, Bragi, Saga, Norns, and Mimir. First, Forseti looks for similar cases of the
same resource type that ended well, and it can ask the agents to discuss the signal. Both can only
lead to a proposal that a person decides. After five unsolved signals of one kind, Norns proposes a
new rule, and Mimir drafts it with the evidence. An owner chooses the action of the draft in the
console, or discards it. The agents then use the rule and close the earlier messages about it. A
problem that returns after a fix needs a person.

**Out of scope.** Writing the check that finds the problem in the inventory before a signal arrives.
A wrong check reports false findings for every resource, so a person writes and reviews it.

![6. Handoff -> Capability. The main stages are object.issue (open), aggregate by fingerprint (rolling), object.rule-candidate {source: handoff, evidence}, shadow evaluation, rule promoted, close_issue signal, comment on GitHub issue + close, capability update (visible in operator briefing).](../../diagrams/generated/fdai-agent-workflows-06.en.svg)

**Tests.** `an_owner_gives_a_drafted_rule_its_action_and_the_agents_use_it`,
`a_signal_without_a_rule_uses_what_worked_for_similar_signals`,
`the_conclusion_of_a_discussion_becomes_a_dry_run_that_a_person_decides`, and
`a_problem_that_returns_after_a_fix_needs_a_person`.

**Anti-scope.** No draft becomes active without an owner.

## 7. Agent health degradation

**Purpose.** Notice a failing agent before a flow breaks.

**Trigger.** Heimdall checks the agents on every tick.

**Runs today.** Heimdall, Odin, Bragi, and Saga. Heimdall reports an agent that hasn't been seen for
two minutes, an agent whose events failed eight times, and an agent that gets slower or retries more
than it did in the last 72 hours. Bragi tells people once, and Saga also records the recovery. Changes
stop while Thor, Forseti, Heimdall, Vidar, or Saga is down. Odin names the unhealthy agents in its
weekly review.

**Out of scope.** Nothing.

![7. Agent health degradation. The main stages are probe each agent (heartbeat + KPI), audit event, agent_health_signal {agent, severity, evidence}, apply degradation policy per pantheon 11, briefing_update {impact, mitigation_active}, proactive card to admins.](../../diagrams/generated/fdai-agent-workflows-07.en.svg)

**Tests.** `a_stopped_agent_is_reported_once_and_the_roster_shows_it`,
`an_agent_that_gets_slower_than_usual_is_reported`, and `odin_reviews_the_week_and_people_read_it`.

**Anti-scope.** Heimdall doesn't restart an agent. The platform restarts the service.

## 8. Judgment coherence audit

**Purpose.** Prove that the same facts still lead to the same verdict.

**Trigger.** Forseti tests itself once a day.

**Runs today.** Forseti, Norns, Mimir, Bragi, and Saga. Forseti judges the verdicts of the last day
again (at most 500) from the recorded grounds. Norns separates a new release that judges differently
from a judgment that cannot be reproduced. The second one reaches people as an alert, and Mimir asks
for an investigation.

**Out of scope.** Nothing.

![8. Judgment coherence audit. The main stages are fetch recent audit sample (N=1000), re-run judgment on same inputs, coherence_report {mismatches}, classify: rule_change | model_drift | non_determinism, confirm rule delta explains mismatch, object.rule-candidate {type: coherence_alert}, audit alert.](../../diagrams/generated/fdai-agent-workflows-08.en.svg)

**Tests.** `forseti_repeats_its_judgments_and_reports_a_difference`.

**Anti-scope.** The test changes no rule and no earlier verdict.

## 9. Rollback rehearsal

**Purpose.** Find out that an undo is broken before somebody needs it.

**Trigger.** Every shadow change, one proposal of Loki a month, and a real change that waits because nobody
has seen its kind of undo work.

**Runs today.** Loki, Forseti, Var, Thor, Heimdall, Vidar, and Saga. The dry run of a shadow change
reads the current value, and Vidar records what an undo restores as a `rehearsed` rollback. Once a
month, Loki also proposes a real undo on a resource with the tag `fdai-drill: allowed`. It takes turns
between two changes: a harmless tag, and one more instance of a scale set or an App Service plan.
After approval, FDAI makes the change, waits until the inventory shows it, and restores the old value.
Heimdall then waits for an inventory with the old value. Only that is evidence for a real change
([Rollback contracts](agent-pantheon.md#75-rollback-contracts-and-irreversibility)).

When a real change waits for this evidence, Loki proposes the same kind of change on a resource with the
tag, at most once a week for each kind.

**Out of scope.** A monthly rehearsal of every action. Most actions change a security setting, and
switching a protection off and on again is a risk. FDAI does it only when a change needs the evidence, on
a resource that its owner released, and after an approval.

![9. Rollback rehearsal. The main stages are proposed_action {rehearse_rollback, action_type_id}, verdict = hil (all rehearsals HIL), approval, verdict {execute}, apply mutation in shadow env, invoke rollback per rollback_contract, observe post-rollback state, state matches pre-mutation baseline?, audit {rehearsal_result, deviation}.](../../diagrams/generated/fdai-agent-workflows-09.en.svg)

**Tests.** `a_shadow_change_rehearses_its_own_rollback`,
`once_a_month_a_real_undo_is_rehearsed_where_the_owner_allows_it`,
`the_undo_rehearsal_also_covers_a_change_of_size`,
`a_change_waits_until_somebody_has_seen_its_kind_of_undo_work`, and
`an_undo_that_nobody_can_see_proves_nothing`.

**Anti-scope.** This isn't the undo of a real failure. Vidar starts that one by itself.

## 10. Retrospective what-if

**Purpose.** Show what a rule change would have done to earlier cases before anybody activates it.

**Trigger.** Mimir prepares an activation request, or an operator asks in the console.

**Runs today.** Forseti, Norns, Mimir, Var, and Saga. Before a person activates a learned change,
Mimir judges up to 200 earlier verdicts again with it and shows how many would run without a person,
need one, or not be proposed. An operator can ask the same question about a drafted rule and an
action in the console.

**Out of scope.** The question in a chat with Bragi, because the console already answers it. Rules
that check the inventory, because the replay reads recorded verdicts and not earlier states of the
inventory.

![10. Retrospective what-if. The main stages are if rule X existed on 2026-07-01, what would have happened?, fetch audit slice, fetch rule X (shadow overlay), replay with overlay, what-if verdicts, delta analysis, diff summary, report.](../../diagrams/generated/fdai-agent-workflows-10.en.svg)

**Tests.** `refusals_teach_the_agents_and_an_activated_rule_changes_the_next_judgment` and
`an_owner_gives_a_drafted_rule_its_action_and_the_agents_use_it`.

**Anti-scope.** A what-if only reads. It never changes the audit log and never starts an action.

## 11. Operational readiness handoff

**Purpose.** Review a scope before a development team gives it to an operations team. The review finds
gaps that no single change caused, such as an identity with too many rights or a missing backup. Full
design: [operational-readiness.md](../operations/operational-readiness.md).

**Trigger.** The tag `lifecycle-stage: handoff` on a resource group, or a signal whose kind ends with
`ownership_transfer`.

**Runs today.** Huginn, Forseti, Bragi, and Saga. Huginn asks once for each new tag. Forseti counts the
open findings of the scope and names wide rights and missing backups. The result is `clear`,
`needs_review`, or `blocked`. People get an alert with every result, because somebody asked for the review.

**Out of scope.** A signal from a pull request label. FDAI receives no webhook from GitHub, and the
tag or a signal starts the same review.

![11. Operational readiness handoff. The main stages are object.ownership-transfer {scope, submitter, environment}, applicable rules for scope, rule set (+ profile mode), run assurance-twin + deploy-preflight over scope, compose ReadinessReport (clear|needs_review|blocked), audit {verdict, blocks_handoff}, request approval + shadow remediation-PR proposals, approved fixes, object.action-run {result}.](../../diagrams/generated/fdai-agent-workflows-11.en.svg)

**Tests.** `a_handover_is_reviewed_with_the_open_findings_of_its_scope` and
`a_handover_tag_asks_once_and_the_review_names_wide_rights_and_missing_backups`.

**Anti-scope.** The review fixes nothing and is not a check of a deployment
([deployment-preflight.md](../deployment/deployment-preflight.md)). The environment model belongs to
[scope-expansion.md](../fork-and-sequencing/scope-expansion.md).

## 12. Scheduled governed Python task

**Purpose.** Run a reviewed Python task on a virtual machine at a planned time, without giving anybody
a shell.

**Trigger.** A five-field cron expression in UTC that an owner saved in the console.

**Runs today.** Huginn, Forseti, Var, Thor, Heimdall, and Saga. An owner stores a versioned task in the
console and plans it for one Linux virtual machine. Huginn turns each due time into one signal, a
person approves every run, and the executor starts the task once. The executor first checks that the
machine runs and that its agent answers. Only the exit code leaves the executor. Nothing can undo
what a task did, and the approval request says so.

**Out of scope.** A check of the GPU driver, because the task knows best what it needs and can end with
an exit code. Writing a task in a chat with Bragi, because code that runs on a machine needs an
editor and a review.

![12. Scheduled governed Python task. The main stages are raw operator_request {artifact_ref, target}, canonical Event plus trusted inventory context, validate ActionType, capability, freshness, blast radius, Owner HIL request, approval, tool.run-python-on-vm, stage, rehash cache, preflight, bounded execute, VmTaskRun receipt.](../../diagrams/generated/fdai-agent-workflows-12.en.svg)

**Tests.** `a_schedule_runs_a_stored_task_after_a_person_approves_each_run`.

**Anti-scope.** FDAI creates no virtual machine for a task, installs no package or driver, and accepts
no shell command.

## 13. Detection readiness assurance

**Purpose.** Never let the agents act on a resource that they can't see well enough.

**Trigger.** Heimdall checks the resource check itself on every tick and each resource every 5 minutes.

**Runs today.** Heimdall, Forseti, Bragi, and Saga. Heimdall reports when the resource check is
`ready`, `stale`, or `unknown`. Unless it is `ready`, every change needs a person, and people are
told when it stops working.

Heimdall also decides about each resource from six dimensions: discovery, collector configuration,
telemetry, detector binding, pipeline coverage, and action governance. A `blocked` resource always
needs a person. A `partial` one needs a person for changes that show their effect only in
measurements.

**Out of scope.** Nothing.

**Tests.** `without_a_working_resource_check_every_change_needs_a_person_and_people_are_told` and
`a_resource_that_nobody_measures_or_judges_needs_a_person`.

**Anti-scope.** This flow starts no action. It only makes other verdicts stricter.

## 14. Workflow catalog summary

The code enforces one gate for each ActionType: an owner can turn it on only after the shadow days,
samples, and accuracy that the catalog asks for. The last column lists the targets of this design for
the whole flow. No operating environment has measured them yet, and the code doesn't check them.

| # | Name | Starts with | Main agents | Target before real changes |
|---|------|-------------|-------------|----------------------------|
| 1 | Cost-aware remediation | Any proposed change | Njord, Forseti | 14 days; every fix shows its cost |
| 2 | Predictive scale | Forecast | Freyr | 30 days; forecast error below 15 percent; false warnings below 5 percent |
| 3 | DR drill orchestration | Weekly proposal | Loki, Vidar | 3 clean drills |
| 4 | Override -> Discovery | Decision of a person | Norns, Mimir | 60 days; people refuse fewer than 10 percent of the proposed rules |
| 5 | Security escalation | Security signal | Forseti, Heimdall | 30 days; no missed critical event; false alarms below 5 percent |
| 6 | Handoff -> Capability | Unsolved signal | Norns, Mimir | 90 days; fewer than 2 percent wrongly closed messages |
| 7 | Agent health degradation | Health check | Heimdall | 30 days; each failure tested once |
| 8 | Judgment coherence audit | Daily self test | Forseti | 60 days; false alarms below 5 percent |
| 9 | Rollback rehearsal | Dry run, monthly proposal | Loki, Vidar | 3 rehearsals for each ActionType |
| 10 | Retrospective what-if | Activation request, operator | Mimir | None, it only reads |
| 11 | Operational readiness handoff | Tag or signal | Huginn, Forseti | 30 days for each environment; no missed critical identity |
| 12 | Scheduled governed Python task | Cron schedule | Huginn, Thor | 14 days and 30 plans; 99 percent as expected |
| 13 | Detection readiness assurance | Health check | Heimdall, Forseti | 30 days; no resource wrongly called ready |

## Next steps

| To learn about | Read |
|----------------|------|
| The 15 agents and their topics | [agent-pantheon.md](agent-pantheon.md) |
| What is built and what is open | [agent-pantheon-implementation.md](agent-pantheon-implementation.md) |
| How the agents discuss a problem | [conversational-deliberation.md](conversational-deliberation.md) |
| The ActionType schema | [action-ontology.md](../decisioning/action-ontology.md) |
| How a risk becomes a route | [risk-classification.md](../decisioning/risk-classification.md) |
