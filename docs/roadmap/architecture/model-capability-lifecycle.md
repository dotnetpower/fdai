---
title: Model Capability Lifecycle
---
# Model Capability Lifecycle

This document covers how an installation finds, creates, tests, and replaces its language models. What a model may
decide is in [LLM Strategy](llm-strategy.md), and the choice of the chat model is in
[Narrator Routing and Latency](../interfaces/narrator-routing-and-latency.md).

> **Current state (checked 2026-12-27):** in the Rust version an Owner manages models in the Console under
> **Settings**. The resolver that chose models during installation, the signed list of endpoints, and the weekly job
> that proposed replacements were Python and are gone. Their design is in
> [the version before the Rust correction](https://github.com/dotnetpower/fdai/blob/236701bc117adc5858dcdcfc376e782ce4c2abbe/docs/roadmap/architecture/model-capability-lifecycle.md).

## Heterogeneous Endpoint and Gateway Contract

FDAI calls Azure OpenAI deployments directly with a managed identity. **Not built:** self-hosted models with a signed
registration, reserved capacity (PTU) as its own route, and a gateway that proves which model answered.
`infra/modules/llm/apim-ai-gateway` still holds the Terraform files for such a gateway.

## Model Provisioning and Lifecycle

### Deployed Model Discovery

The inventory knows model deployments as the resource type `llm-model-deployment`. The Console also asks Azure for
the model catalog of a region, the free quota, and the deployments of an account
(`crates/adapters/fdai-adapter-cloud/src/model_provisioning.rs`).

Seeing a model gives no right to use or change it.

### Capability Preferences Registry

`rule-catalog/llm-registry.yaml` lists preferred model families for each task, without fixed versions. It is a
recommendation in the repository. No Rust service reads it.

### Bootstrap Provisioner

The installer doesn't choose models by itself. See
[Deployer-Scoped LLM Provisioning](../deployment/dev-and-deploy-parity.md#deployer-scoped-llm-provisioning). In the
Console, the steps are:

1. The Console lists the models that the region offers. Models that Azure is about to retire are left out.
2. It suggests half of the free quota for each deployment.
3. An Owner starts the job. [Deployment from the Console](llm-strategy.md#deployment-from-the-console) describes the
   checks and the records.
4. The job counts as done when Azure reports `Succeeded` and the model answers a short test question. The test
   contains no data of the installation.

### Provisioning Completeness Gate

**Not built.** Nothing compares the wanted with the existing models at start. When a second model is missing, a new
case goes to a person ([Mixed-Model Family Strategies](llm-strategy.md#mixed-model-family-strategies)).

### Runtime Resolution

The deployment comes from the settings or from a `resolved-models.json` file. A model that isn't there fails the call;
FDAI doesn't start with a hidden replacement. `model_compat.rs` learns from a rejected request which settings a model
accepts, so a new name of a deployment needs no code change.

### Escalation Ladder Policy

**Not built.** See [LLM Strategy](llm-strategy.md#escalation-ladder-policy).

### Narrator routing and latency

See [Narrator Routing and Latency](../interfaces/narrator-routing-and-latency.md).

### T2 Primary Routing and Governed Recovery

`model_routing_policy.rs` keeps the first working model as long as it is fast enough. After errors or slow answers it
takes the next one and goes back later. This changes only which model answers, never what is allowed. An Owner can
save the two T2 models in **Settings**; the action type `ops.switch-t2-proposer-route` isn't connected to it.

### Reconciler Job

**Not built.** No job watches for newer or retiring models or opens a pull request. The Console shows the retirement
when somebody opens the model catalog. Check the retirement dates of your models yourself.

### Mixed-Model Family Strategies

The vote in T2 needs two different models. The code compares the names of the models, not of their publishers, so two
models of the same publisher count as different.

### Fork vs Upstream Split

Names of accounts, regions, and deployments are settings of an installation and never part of the repository.

## Related docs

| To learn about | Read |
|----------------|------|
| Tier boundaries and quality gates | [LLM Strategy](llm-strategy.md) |
| Presentation-only model selection | [Narrator Routing and Latency](../interfaces/narrator-routing-and-latency.md) |
| Deployment provisioning constraints | [Development and Deployment Parity](../deployment/dev-and-deploy-parity.md) |
| Delivery status and remaining work | [Implementation ledger](../../roadmap-implementation/architecture/model-capability-lifecycle.md) |
