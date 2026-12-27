---
title: Fork Seam Recipes
---

# Fork Seam Recipes

For each part of FDAI that a downstream fork may want to change, this document says how you change it
today, or that you can't yet. Read the
[Downstream Fork Guide](downstream-fork-guide.md) first; it owns the fork model, the one hard rule, and
upstream sync.

> **Status (2026-12-27):** The recipes were written for the Python version, which had a container with
> replaceable providers. That code was removed, and Rust has no container, no plug-in loader, and no
> composition root in a fork. The sections below describe the Rust version; the headings keep the old
> names so that existing links work. The Python recipes are in the
> [Git history](https://github.com/dotnetpower/fdai/blob/68d2b06b9568f35a92428a00fd1daf81e3261053/docs/roadmap/fork-and-sequencing/downstream-fork-seam-recipes.md).

A fork has four supported ways to change FDAI:

| Way | Use it for |
|-----|------------|
| Setting | Endpoints, channels, and limits in [`runtime-settings-catalog.json`](../../../config/runtime-settings-catalog.json) |
| Catalog or policy file | Rules, action types, and ontology declarations under [`rule-catalog/`](../../../rule-catalog) and [`policies/`](../../../policies) |
| Terraform input | Compute, database, network, and event bus choices in [`infra/variables.tf`](../../../infra/variables.tf) |
| Own crate or service | Code that calls FDAI over its HTTP API or its event topics |

Everything else needs an upstream change, because the services are on the
[framework surface](../../../scripts/lib/framework-surface.txt).
[Project Structure: Dependency Injection](../architecture/project-structure-dependency-injection.md)
lists every seam and its current limit.

### 5.1 Azure OpenAI adapters (LlmBindings)

Choose the Azure OpenAI deployments in the Console settings. The Console saves the resolved models, and
`LLM_RESOLVED_MODELS_PATH` can name another file. Never commit that file: it carries deployment names and
endpoints. A provider other than Azure OpenAI needs an upstream change.

### 5.2 OperatorMemoryStore (in-memory / Postgres / custom)

No replaceable store exists. The Console reads the `operator_memory` table in PostgreSQL, and no Rust code
writes it.

### 5.3 HilRejectMaterializer + second-approval channel

No replaceable part exists. Var keeps approval requests in
[`people.rs`](../../../services_rs/core-control-plane/src/agent_runtime/agents/people.rs). Norns counts the
rejections of a rule in [`learn.rs`](../../../crates/core/fdai-agents/src/learn.rs) and, when people reject
most of its proposals, suggests that FDAI stops proposing it.

### 5.4 WebSearchProvider

Not built. No service searches the web.

### 5.5 HilChannel (Teams / Slack / custom)

People answer approval requests in the Console. Notices go to the webhook, Slack, Teams, and email
destinations that you save in Settings; see
[`operational_alert_dispatcher.rs`](../../../services_rs/core-control-plane/src/operational_alert_dispatcher.rs).
To connect another system, receive the generic webhook in your own service.

### 5.6 ScopeResolver (ARM id -> OperatorScope)

Not built. Roles apply to the whole installation, so a fork can't limit an operator to a part of the
resources.

### 5.7 CriticModel + JudgeModel (debate activation)

Not built. Rust has no critic or judge model.

### 5.8 Rule catalog additions

1. Add the rule as a YAML file under [`rule-catalog/catalog/`](../../../rule-catalog/catalog), with an id
   prefix that upstream doesn't use.
2. Add its Rego policy and the policy test under [`policies/`](../../../policies).
3. Follow the [Rule authoring guide](../../../rule-catalog/RULE_AUTHORING_GUIDE.md), and run
   `opa test policies/`.

Core synchronizes the catalog at startup from the tree at `FDAI_REPO_ROOT`. The `-custom` and `-overrides`
directories are not read, so put new files next to the upstream ones and keep upstream files unchanged.

### 5.8a Ontology ObjectType / LinkType additions

Add the declaration under [`rule-catalog/vocabulary/`](../../../rule-catalog/vocabulary) before the rule
that refers to it. `FDAI_RULE_CATALOG_DIR` can name another catalog. Core refuses an invalid catalog as a
whole. A new type stays empty until something writes objects of that type; the Azure inventory observer
writes only the types in its own mapping.

### 5.9 Risk overlays (Rego)

Not supported. The risk table is
[`risk-classification.yaml`](../../../rule-catalog/risk-classification.yaml), and it is compiled into Core.
A fork can't change it without a change to the framework surface. An Owner can set the mode of each action
type in the Console.

### 5.10 Runtime failure modes and hold for review contracts

Your own code must keep the same behavior as the services:

- A missing or stale source is reported as `unavailable`. It never becomes a healthy or empty result.
- Missing evidence makes a decision stricter. It never allows a change.
- A failed call to the isolated executor leaves the run unfinished and visible.
- A timeout after a request was sent is an unknown outcome. Read the resource before you try again.

### 5.11 Testing your fork end-to-end

```bash
make gates      # architecture, hygiene, and migration checks
make check      # the same gates, a workspace build check, and all tests
opa test policies/
```

Rust tests live next to the code they test. Keep the tests of your crate in your crate, and don't disable an
upstream test.

### 5.12 ActionType catalog additions

Add the YAML file under [`rule-catalog/action-types/`](../../../rule-catalog/action-types). A new action type
starts in shadow. FDAI can judge it and ask a person about it, but it changes nothing until the
[isolated executor](../../../services_rs/isolated-executor/src/provider.rs) has code for it, and that code is
an upstream change.

### 5.13 Delivery adapter (custom publisher)

Not built. Rust has no pull request publisher and no replaceable delivery adapter. The traits in
[`change_bridges.rs`](../../../crates/ports/fdai-ports/src/change_bridges.rs) describe a deployment gate and
an ITSM bridge, but nothing implements them.

### 5.14 Console ReadPanel additions

No panel registry exists. The Console renders its pages from
[`console_rs/`](../../../console_rs), which is on the framework surface. Show your own data in your own web
app, or propose the page upstream.

### 5.15 Fork entry point (entry.py)

Not needed. Each service has its own `main.rs`, and settings select its behavior. Give your own code its own
crate and its own `main.rs`, and deploy it beside the FDAI services. The crates in
[`extensions_rs/`](../../../extensions_rs) are placeholders that no service loads.

### 5.16 Manual distillation (`ManualSource` / `ManualClassifier` / `Distiller`)

Not built. No Rust code turns operating manuals into rule candidates; an uploaded document only adds
knowledge to the ontology. Write the rule by hand, as in
[5.8](#58-rule-catalog-additions). Keep manuals and the rules that you derive from them out of upstream.

### 5.17 Capability bundle registration

Not built. No code loads, checks, or enables a bundle. The
[Capability Bundle Lifecycle](../architecture/capability-bundle-lifecycle.md) document owns the design.

## Related docs

| To learn about | Read |
|----------------|------|
| Fork model and sync procedure | [Downstream Fork Guide](downstream-fork-guide.md) |
| A worked design example | [Fork Example Vertical](downstream-fork-example-vertical.md) |
| Delivery status and remaining work | [Implementation ledger](../../roadmap-implementation/fork-and-sequencing/downstream-fork-seam-recipes.md) |
