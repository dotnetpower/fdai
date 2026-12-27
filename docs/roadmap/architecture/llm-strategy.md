---
title: LLM Strategy
---
# LLM Strategy

This document covers when FDAI uses a language model, what the model may decide, and how its cost is limited.

> **Current state (checked 2026-12-27):** the Rust version uses far fewer model calls than this design planned. Rules
> decide without a model, similar cases are found by comparing words, and models are asked only in chat and in
> discussions. The quality gate with a verifier, embeddings, result caches, and the resolver that writes
> `resolved-models.json` belonged to the Python version. That design is in
> [the version before the Rust correction](https://github.com/dotnetpower/fdai/blob/236701bc117adc5858dcdcfc376e782ce4c2abbe/docs/roadmap/architecture/llm-strategy.md).

## Model Tiers

| Tier | Task | In the Rust version |
|------|------|---------------------|
| **T0** | A rule decides | OPA policies and the risk table; no model |
| **T1** | A similar case is known | A comparison of signal names in finished cases (`crates/core/fdai-agents/src/similar.rs`); no model and no embeddings |
| **T2** | The case is new | Two different models are asked in a discussion (`pantheon_deliberation/part6_unsolved_signals.rs`) |

The planned shares (70 to 80 percent for T0, 15 to 20 for T1, 5 to 10 for T2) are goals. Nobody has measured them.

### Tier Boundaries

T1 is asked only when no rule names an action, and T2 only when T1 finds nothing. T1 needs at least two similar cases
that worked and none that failed.

## T1 - Lightweight Tier

T1 has no model. An action from a similar case goes to Forseti like any other proposal, with the limits that the
action type sets for `t1`.

## T2 - Reasoning Tier (Quality Gate Required)

- **Two models:** both get the same question and don't see each other's answer. They must name the same action from
  the catalog. With only one model, or with two different answers, a person decides.
- **No authority:** the shared answer is a proposal. Forseti judges it, and the action type sets the limit for `t2`.
  Every shipped action type only records it (`shadow_only`).
- **Second model:** Core looks for another chat model on the connected Azure OpenAI account
  (`crates/adapters/fdai-adapter-cloud/src/deployed_models.rs`).

A separate verifier, checked citations, and a computed confidence aren't built.

### Outcome Semantics

A vote ends with an agreed action, with two different answers, or without enough answers. Only an agreed action goes
to Forseti. An unanswered question stays open and the next discussion tries again.

### Rubric Gate (hallucination filter)

**Not built.** See [Hallucination Rubric Gate](../decisioning/hallucination-rubric-gate.md).

## Prompt-Injection Defense

Names, tags, logs, and answers of tools are data. A discussion puts such text between markers, shortens it, and
removes instructions from it. An answer that contains a secret or claims to have changed something is rejected
(`sanitize_llm_turn_output`). Even a wrong answer can't start a change, because rules, approval, and the executor
decide.

## Data Privacy and Residency

FDAI sends text only to the Azure OpenAI account of the installation, with a managed identity and without a stored
key. Text from chat and from your resources can be part of a request. Choose a region and an account that fit your
rules. A local model or a choice by the kind of event isn't built.

## Provider Abstraction

All calls go through `KeylessAzureAdapter` in `crates/adapters/fdai-adapter-cloud/src/lib.rs`.
`model_compat.rs` learns which settings a model accepts, and `model_routing_policy.rs` chooses among working models
by speed and errors.

### Heterogeneous Endpoint and Gateway Contract

**Not built:** self-hosted models with signed registration, a gateway that proves which model answered, and reserved
capacity (PTU) as a separate route. `infra/modules/llm/apim-ai-gateway` holds Terraform for a gateway that no Rust
code checks.

## Model Provisioning and Lifecycle

### Capability Binding Policy

`rule-catalog/llm-registry.yaml` lists preferred model families for each task. No Rust service reads it. In a running
installation the choice of an operator in **Settings** counts.

### Bootstrap Provisioner

The program that chose models during installation was Python and is gone. The installer or an Owner now names or
creates the deployment. See
[Deployer-Scoped LLM Provisioning](../deployment/dev-and-deploy-parity.md#deployer-scoped-llm-provisioning).

### Deployment from the Console

An Owner can also create model deployments from **Settings** in the Console. The Console then calls Azure
itself. This path does **not** go through Thor and the [isolated executor](../agents/agent-pantheon.md),
and one Owner is enough. These rules apply:

- The approver is the Owner who signed in. The request can't name another person, and the shared control
  token isn't accepted.
- Before anything starts, the Console checks the emergency stop and the read-only runtime policy, and
  stores the job with its approver. When one of these steps fails, nothing starts.
- The Console repeats the check before each deployment, and stores a record before the call and after it
  (`state_kv` keys that start with `model-deployment-change:v1:`). A record in the state `started` means
  that nobody knows the result.

There is no automatic undo on this path.

### Provisioning Completeness Gate

**Not built.** After a deployment, the Console waits until Azure reports success and asks the model for a short
answer. Whether two different models exist is only checked when a discussion needs them.

### Runtime Resolution

The code contains no fixed model name. The adapter takes the deployment from the settings, or from a
`resolved-models.json` file when one is there.

### Escalation Ladder Policy

**Not built.** The ladder from a cheap to a stronger model existed only as a trial in Python.

### Narrator routing and latency

The choice of the chat model is described in
[Narrator Routing and Latency](../interfaces/narrator-routing-and-latency.md).

### T2 Primary Routing and Governed Recovery

When a model fails or is too slow, the router takes the next one. The two votes of a discussion always come from
different models. Changing the route through an approval of its own isn't built.

### Reconciler Job

See [Model Capability Lifecycle](model-capability-lifecycle.md#reconciler-job). It isn't built.

### Mixed-Model Family Strategies

T2 needs two different models on the connected account. When there is only one, every new case goes to a person. This
is a safe state, not an error.

### Fork vs Upstream Split

The repository contains no names of deployments, regions, or accounts. They are settings of the installation.

## Rule-to-Decision Lookup Pipeline

1. Core evaluates the active rules against the inventory with OPA. A match is a finding with a proposed action.
2. Without a rule, T1 looks at similar cases, then T2 at the next discussion.
3. Forseti combines the action type, the risk table, the environment, and what was learned, and decides: no, ask a
   person, or start.

### Ontology Foundation

Types of resources, links, signals, and actions are files in `rule-catalog/vocabulary/`. Core loads them at start and
writes them to PostgreSQL. The most used links between resources:

| Link | Meaning |
|------|---------|
| `contains` | A resource is inside another one, for example a subnet in a network |
| `attached_to` | A resource belongs to another one, for example a disk to a virtual machine |
| `depends_on` | A resource needs another one to work |
| `peered_with`, `routes_to` | Network connections |

The links show how many resources a change can affect. The full model is in
[FDAI Operating Ontology](operating-ontology.md).

### Concrete Rule semantics

A rule names the resource types it applies to and the policy that checks them. A check without the needed data gives
no result, and never "all good".

### Rule as Ontology Artifact

A rule is a YAML file in `rule-catalog/`. Its fields are described in
[Rule Catalog Collection](../rules-and-detection/rule-catalog-collection.md).

### Pipeline Stages and ActionTypes (distinct concepts)

A stage is a step of a decision and is only recorded. An action type is a kind of change that has a definition in the
catalog. Only an action type can lead to a change.

### ActionType Contract

Each action type is a file in `rule-catalog/action-types/` with these parts:

| Field | Meaning |
|-------|---------|
| `operation`, `interfaces` | What kind of change it is |
| `rollback_contract`, `irreversible` | How it is undone, and whether that is complete |
| `default_mode`, `promotion_gate` | It starts as `shadow`; what it must show before it may change resources |
| `preconditions`, `stop_conditions` | When it must not start, and when it must stop |
| `blast_radius` | How many resources it may affect |
| `ceiling_by_tier` | The most that a rule, a similar case, or a model may do with it |

Core and the isolated executor read the same file, so a caller can't weaken a limit.

#### Operation Verbs

`create`, `update`, `delete`, `disable`, `enable`, `tag`, `drop`, `purge`, `scale`, `restart`, `failover`, `rotate`,
`revert`, `attach`, `detach`, and `quarantine`. The names don't depend on a cloud.

#### Interfaces

Labels such as `ControlPlane`, `DataPlaneMutating`, or `RequiresInventoryFresh` describe an action type. The limits
that are enforced are the fields in the table above.

### Layered Lookup Pipeline

**Not built** as six layers. The tables for learned actions, embeddings, and stored T2 results exist, but nothing
writes to them. See [Rule Lookup Ontology Storage](rule-lookup-ontology-storage.md).

### Signature Composition

**Not built.** Nothing is reused by a hash of the situation, so no result can be out of date in a cache.

### Reuse Audit (every layer, including hits)

A verdict stores its grounds: the rule or the similar cases, the tier, and the facts it used. Forseti can repeat the
judgment from them.

### Fork Extension (self-extending ontology)

An organization adds its own types, rules, and action types as files, for example in
`rule-catalog/action-types-custom/`. An unknown resource type never creates a new type by itself.

### Ontology Storage Layout

See [rule-lookup-ontology-storage.md](rule-lookup-ontology-storage.md).

## Cost Controls

Three layers limit model calls. The limits are in `config/llm-guardrails-policy.json`.

| Layer | Limits | Code |
|-------|--------|------|
| 1 | Calls, tokens, and cost of one conversation, discussion, or incident | `crates/core/fdai-domain-core/src/llm_guardrails.rs` |
| 2 | All calls of one process; urgent work goes first; repeating answers are cut off | `crates/adapters/fdai-adapter-cloud/src/llm_governor.rs` |
| 3 | The budget of the installation in PostgreSQL, with a reserve for incidents and a stop switch | `services_rs/core-control-plane/src/llm_budget_lease.rs` |

Without the database, rules go on, T2 is left to people, and chat gets a small allowance. Only people can raise a
budget or release the stop switch.

### L4 cache lifecycle decision

**Not built.** The decision for the Python version was one writer and one owner of the cache, with old parts removed
as a whole. It counts only when a result cache is added.

## Improving T1 (Distillation)

Norns learns from closed cases whether people refuse a change or whether it often fails, and Mimir checks each
proposal. A person has to activate it. Nothing trains a model.

## Quality Measurement

An action type has to show results in shadow mode before it can be promoted. A separate test set for models, a
measured rate of invented answers, and the rate of disagreement aren't built.

## Open Decisions

- [ ] Decide whether T1 needs embeddings, based on cases it misses today.
- [ ] Decide whether a T2 proposal needs a check beside the agreement of two models.
- [ ] Decide whether `rule-catalog/llm-registry.yaml` stays without a reader.
- [ ] Decide on a local model for text that must not leave a region.

## Related docs

| To learn about | Read |
|----------------|------|
| Delivery status and remaining work | [Implementation ledger](../../roadmap-implementation/architecture/llm-strategy.md) |
