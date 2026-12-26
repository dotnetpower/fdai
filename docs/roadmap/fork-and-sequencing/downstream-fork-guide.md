---
title: Downstream Fork Guide
---

# Downstream Fork Guide

> **Pure-Rust workspace cutover:** Per [ADR-0005](../architecture/decisions/0005-pure-rust-runtime-cutover.md), the protected framework surface (`scripts/lib/framework-surface.txt`) now governs Pure-Rust crates (`crates/core/fdai-domain-core/`, `crates/contracts/fdai-contracts/`, `crates/ports/fdai-ports/`, `services_rs/core-control-plane/`, `services_rs/operator-service/`, `tools_rs/fdai-xtask/`, `console_rs/`). Downstream forks customize via Rust trait implementations (`crates/ports/fdai-ports`), extension crates (`extensions_rs/`), and `rule-catalog/` overlays, verified with `make check` (`cargo test --workspace` + `fdai-xtask`).

How to create a downstream FDAI distribution, keep it synchronized, and limit or extend
capabilities through supported seams. This is the single entry point for **fork maintainers**.
A fork packages a customization profile; it is not a deployment, tenant, environment, or
production state.

The upstream repo is deliberately generic and customer-agnostic
([generic-scope.instructions.md](../../../.github/instructions/generic-scope.instructions.md)).
A fork contains downstream adapter implementations and catalog or presentation overlays that
cannot remain generic. Deployment values, tenant identity, secrets, environment, and promotion
state remain in deployment configuration or a secret store. The rules below let a fork sync with
upstream without conflict and keep customer values out of upstream history.

CI runner selection is a separate operator choice. A fork marker does not enable elastic pools,
grant publication authority or select a deployment target. Configure the pool flag and isolated
controller credentials outside source, retain native PR approval and production source verification,
and verify capacity before activation. See the [CI pool design](../deployment/deployment-resource-conventions.md#opt-in-ci-routing-and-independent-canaries).

Prerequisites: read
[project-structure.md § Customization via Dependency Injection](../architecture/project-structure.md#customization-via-dependency-injection)
first for the DI seam catalog, plus
[architecture.instructions.md](../../../.github/instructions/architecture.instructions.md)
for the T0/T1/T2 trust router and quality-gate concepts referenced
throughout this guide. Also read
[ADR-0002](../architecture/decisions/0002-independent-runtime-axes.md) for the independent
runtime and customization axes. This document turns those references into procedural recipes.
The legacy [implementation-plan compatibility record](implementation-plan.md) preserves historical
proposal identifiers only. Use this guide and the current owner documents for supported fork
behavior and remaining work.

**Contents**

1. [Fork model at a glance](#1-fork-model-at-a-glance)
2. [Day-1 checklist](#2-day-1-checklist)
3. [The one hard rule](#3-the-one-hard-rule)
4. [Repo layout for a fork](#4-repo-layout-for-a-fork)
5. [Seam recipes and example vertical](#5-seam-recipes-and-example-vertical) - links out to companion docs
6. [Upstream sync + version-pinning strategy](#6-upstream-sync-procedure)
7. [Anti-patterns](#7-anti-patterns)
8. [Where to go next](#8-where-to-go-next)

**Recurring terms.** "Deny-by-default fake" = an upstream in-memory
Protocol implementation that returns empty / rejected on every call
(e.g., `NoOpWebSearchProvider`, `InMemoryHilChannel`), so a fork that
forgets to bind a real adapter fails safe rather than silently opening
a hole. "Shadow-before-enforce" = the invariant that every new
ActionType ships with `default_mode: shadow` (judge and log only, no
execution) and is promoted to `enforce` only after its declared
`promotion_gate` is measured green - defined in
[coding-conventions.instructions.md § Safety](../../../.github/instructions/coding-conventions.instructions.md#safety).

Every fork-added ActionType and state-changing workflow step inherits all seven constitutional
safeguards. A provider binding, catalog entry, environment, or fork marker never promotes
authority, waives a safeguard, or turns a new composition directly into enforce mode.
The upstream scheduled SLO-burn binding follows the same boundary: a deployment supplies a
non-empty catalog and an optional schedule, while missing telemetry remains retry-required.
Upstream ships no tenant schedule, scope, credential, or healthy-result fallback.
## 1. Fork model at a glance

- **Upstream** = this repository. Ships the generic control plane
  (core engine, DI seams, deny-by-default fakes, catalog schemas).
- **Fork** = an optional downstream distribution. Contains concrete adapters and capability,
  catalog, policy, or presentation overlays applied through supported seams.
- **Deployment** = a running instance of upstream or a fork. Supplies tenant identity, secret
  references, resource scope, environment, and promotion state outside source control.
- **Direction of contribution**: upstream never pulls from a fork.
  A fork pulls from upstream `main` for improvements. When a fork
  produces a change that would be useful for every customer, the
  change is **scrubbed of customer values** and shipped as a
  standalone upstream PR.

The axes remain independent:

| Axis | Examples | Does a fork select it? |
|------|----------|------------------------|
| Distribution | upstream, downstream fork | yes - source/package boundary only |
| Optional vertical package | available or unavailable, enabled or disabled per deployment | no |
| Deployment environment | dev, staging, production | no |
| Evidence profile | authoritative, fixture | no |
| Autonomy | shadow, enforce per capability | no |
| Human and executor identity | Entra App Roles, Managed Identity | no |
| Installation path and release channel | source, offline package, Hub-managed; `DEV`, `RELEASE_CANDIDATE`, `RELEASE` | no |
| Approval profile | multi-operator, single-operator production | no |

One fork can have no deployments or several deployments in different environments. Upstream can
also be deployed directly. `.fdai-fork`, `FDAI_FORK`, and `git config fdai.fork true` enable
repository-integrity checks only; runtime code must not branch on them.

The one-command source deployment and its keyless Trial apply equally to upstream and forks.
A fork marker, clean checkout, or artifact signature never grants entitlement or starts a new
Trial. Only the upstream integrity signing key on the installing workstation selects the
[installation entitlement](capability-licensing.md#key-holder-installation-entitlement), and every
distribution verifies entitlements against the packaged upstream integrity public key. An
installation entitlement grants nothing outside the exact distribution, installation, and
deployment digests it carries, so a fork cannot reuse one from another installation. The Trial
check, the [expiry watermark](capability-licensing.md#trial-expiry-watermark), and that key belong
to the framework surface, so a fork must not edit, hide, or replace them. Preserve the
installation-bound record across upgrades: a fork that supplies a record bound to another
installation receives no capability, and runtime enforcement resolves through the shared license
entitlement authority rather than any fork-supplied check. Durable Trial storage, its Core
composition, its anchored activation writer, its AKS source-deployment wiring, and AKS
key-holder entitlement issuance exist; the Container Apps runtime's binding input remains open in
[Source Deployment](../deployment/source-deployment.md).

The optional [accepted-entitlement source](capability-licensing.md#optional-accepted-full-grant-source)
can change the private storage adapter, never the packaged issuer trust, exact binding, Trial
clock/anchor or watermark. A confidential carrier is transport, not a fork license or authority.

An optional vertical package is also independent from the fork boundary. For example,
[`fdai-cost-governance`](../architecture/finops-package-architecture.md) can be included in a
reviewed upstream or downstream image, then enabled or disabled for each deployment. Package
availability, deployment enablement, principal access, and per-action shadow or enforce mode remain
separate decisions. Do not create a customer fork only to hide Cost Governance, and do not use fork
detection to select its data collection, Console navigation, or execution posture. Base-only
profiles exclude package assets; compatibility or package tests explicitly compose an enabled package.
Package graph materialization and event publication are separate. A package can materialize a
reviewed graph lifecycle object without registering a bus topic. Only upstream can change
`AgentSpec.owns`, which lists publishable single-writer object types.

A downstream extension package can expose one documented authority-neutral facade for its
factories, resource loaders, readiness types, and reviewed adapters. The fork composition root can
import that facade instead of reaching into private modules. Core still cannot import the optional
package, and a public export changes discoverability only. It cannot select availability,
enablement, user access, action mode, approval, promotion, or execution authority.

## 2. Day-1 checklist

Do these before your first `git commit` on the fork.

1. **Confirm the baseline is green on your fresh clone**:
  `uv sync` then `scripts/verify.sh --all`. This fresh-clone boundary is an
  explicit whole-repository check. If the upstream test suite
   fails on an untouched checkout, stop and diagnose before adding
   any fork code - the fork must never inherit a red baseline.
2. **Clone with a distinct default branch name** (optional but
  recommended): `fork/main` or `distribution/main` so no `git push`
   accidentally targets upstream.
3. **Verify `git remote -v`**: `origin` MUST point at your fork
   repository, NOT at `dotnetpower/fdai`. Getting this wrong
   once has a chance of leaking customer commits upstream.
4. **Enable secret scanning** in the fork's CI - reuse the upstream
   `scripts/quality/repository/check-punctuation.sh`,
   `scripts/quality/repository/check-guids.sh`, `scripts/quality/architecture/check-core-imports.sh`, and
   `scripts/quality/localization/check-translations.sh`. **These are not sufficient on
   their own.** `check-guids.sh` matches the `8-4-4-4-12` hex shape
   only; it does not know about your customer's resource names,
   endpoints, bearer-token prefixes, or short account ids. Add
   fork-specific regex patterns (a `check-customer-tokens.sh` in
   the same style) covering: resource-name prefixes your customer
   uses (`acme-prod-*`), hostname suffixes (`*.customer.example`),
   API token prefixes if any (`sk-...`, `xoxb-...`, `Bearer eyJ`),
   and short account ids (12-digit AWS, 6-hex GCP project prefix).
   Run an OSS secret scanner (`gitleaks`, `trufflehog`) alongside.
5. **Never commit** an Azure tenant / subscription id, a customer
   resource name, an endpoint, or a secret. Load them from
   environment or Key Vault at runtime. Every SDK-family secret
   (API key, connection string, DSN with password) goes through
   `fdai.shared.providers.secret_provider.SecretProvider` -
   the Protocol contract forbids logging or persisting the value.
6. **Create a `fork/` top-level directory** for
   fork-owned modules. This is where your composition-root override,
   adapters, and rule additions live. `core/` stays 100% upstream.
7. **Register your fork package in `Cargo.toml`**: add your
   `fork/` directory to `[tool.setuptools.packages.find]` (or the
   equivalent for your build backend) and register your process
   entry point under `[project.scripts]`. The upstream `pyproject`
   ships a working baseline; the fork edit is a minimal delta.
8. **Wire your composition root**: a thin Python module that imports
   upstream `default_container(...)` and applies `dataclasses.replace`
   to swap the seams your fork owns. Rename your process entry point
   to import from this module instead of upstream's `__main__`.
9. **Set up upstream sync**: `git remote add upstream
   https://github.com/dotnetpower/fdai.git`. Rehearse the
   [Upstream sync procedure](#6-upstream-sync-procedure) once before
   the first divergence.

## 3. The one hard rule

Never edit a path listed in
[`framework-surface.txt`](../../../scripts/lib/framework-surface.txt). Definitions under core,
composition, shared contracts and providers, agents, the capability-licensing runtime binding,
durable Trial store and activation writer, and trust package, the Trial expiry watermark's state
publisher, Operator stamp, and Console watermark, schemas, and repository instructions
are upstream-owned. A fork adds
implementations, catalog entries, and overlays through the seams in its own package.

Use the [Fork Customization skill](../../../.github/skills/fork-customization/SKILL.md) as the
decision procedure. If no seam exists, open an upstream issue or compose a fork-local wrapper. Do
not patch the definition. `check-protected-paths.sh` enforces this boundary in fork mode, while the
signed integrity manifest detects offline framework-surface drift. Because the same upstream key
also signs licenses, the checker accepts only the exact manifest shape and rejects every other
signed document in either mode.

Verify a checkout offline at any time:

```bash
scripts/integrity/check-integrity.sh        # signature + content, fully offline
```

The `framework-integrity` gate in `scripts/verify.sh` runs it
automatically once the signed manifest exists.

The executable productization gate validates package contracts and builds the wheel. A separate
focused integration test exercises the deployment CLI from its project environment. A clean
isolated wheel installation remains a release-batch check and is not implied by either local
result. These checks also do not establish reproducible signed-bundle construction through a
double-build comparison. The current automatic-version workflow publishes version metadata and a
tag only; forks must not treat it as a protected release-batch, signed-bundle publication, or
installation gate.

In the upstream signer checkout, the tracked pre-commit wrapper hashes the staged Git index and
writes the refreshed manifest and signature directly to the index before quality gates snapshot
it. It does not modify worktree copies.
Partially staged framework files therefore attest only their staged content, and unrelated
worktree integrity edits remain available for their owning session. Pre-push verification still
checks the committed snapshot before publication. Index generation retains the staged manifest's
existing `generated_at` value so a repeated pre-commit pass produces byte-identical artifacts.

## 4. Repo layout for a fork

Recommended shape:

```
customer-x-fork/
  fork/
    __init__.py
    composition_root.py    # calls upstream default_container() + replace()
    entry.py               # customer process entry (was __main__.py upstream)
    adapters/
      web_search.py        # concrete WebSearchProvider
      hil_channel.py       # concrete HilChannel (Teams / Slack)
      scope_resolver.py    # ARM-id -> OperatorScope parser
    rules/
      customer.yaml        # per-customer rule catalog additions
    overlays/
      risk_gate.rego       # per-customer risk ceiling overlays
  <upstream tree, unchanged>
```

Everything under `fork/` is customer-owned. Upstream files remain
byte-identical except for `Cargo.toml` (a fork MAY add its own
package + entry point).

## 5. Seam recipes and example vertical

The per-seam cookbook lives in a companion file:
[downstream-fork-seam-recipes.md](downstream-fork-seam-recipes.md).
Each recipe follows the same shape - **when to override**, **the
seam**, **how to bind**, **how to test** - and every snippet
assumes Python 3.12+ and the upstream package importable as
`fdai`. The recipes are organised in bind-order (you typically
land ObjectType before the Rule that references it, ActionType
before the Rule that names it, and so on):

The [2026-07-06 standard-set record](implementation-plan.md) preserves historical identifiers and
the tested M1.2 probe set only. It is not a current fork-adoption sequence; use this guide and the
focused owner documents linked by each recipe.

| Recipe | Topic |
|--------|-------|
| [5.1](downstream-fork-seam-recipes.md#51-azure-openai-adapters-llmbindings) | Azure OpenAI adapters (`LlmBindings`) |
| [5.2](downstream-fork-seam-recipes.md#52-operatormemorystore-in-memory--postgres--custom) | `OperatorMemoryStore` (in-memory / Postgres / custom) |
| [5.3](downstream-fork-seam-recipes.md#53-hilrejectmaterializer--second-approval-channel) | `HilRejectMaterializer` + second-approval channel |
| [5.4](downstream-fork-seam-recipes.md#54-websearchprovider) | `WebSearchProvider` |
| [5.5](downstream-fork-seam-recipes.md#55-hilchannel-teams--slack--custom) | `HilChannel` (Teams / Slack / custom) |
| [5.6](downstream-fork-seam-recipes.md#56-scoperesolver-arm-id---operatorscope) | `ScopeResolver` (ARM id → `OperatorScope`) |
| [5.7](downstream-fork-seam-recipes.md#57-criticmodel--judgemodel-debate-activation) | `CriticModel` + `JudgeModel` (debate activation) |
| [5.8](downstream-fork-seam-recipes.md#58-rule-catalog-additions) | Rule catalog additions |
| [5.8a](downstream-fork-seam-recipes.md#58a-ontology-objecttype--linktype-additions) | Ontology `ObjectType` / `LinkType` additions |
| [5.9](downstream-fork-seam-recipes.md#59-risk-overlays-rego) | Risk overlays (Rego) |
| [5.10](downstream-fork-seam-recipes.md#510-runtime-failure-modes-and-hold-for-review-contracts) | Runtime failure modes and abstain contracts |
| [5.11](downstream-fork-seam-recipes.md#511-testing-your-fork-end-to-end) | Testing your fork end-to-end |
| [5.12](downstream-fork-seam-recipes.md#512-actiontype-catalog-additions) | `ActionType` catalog additions |
| [5.13](downstream-fork-seam-recipes.md#513-delivery-adapter-custom-publisher) | Delivery, incident-platform, and on-call provider bindings |
| [5.14](downstream-fork-seam-recipes.md#514-console-readpanel-additions) | Console `ReadPanel` additions |
| [5.15](downstream-fork-seam-recipes.md#515-fork-entry-point-entrypy) | Fork entry point (`entry.py`) |
| [5.16](downstream-fork-seam-recipes.md#516-manual-distillation-manualsource--manualclassifier--distiller) | Manual distillation (`ManualSource` / `ManualClassifier` / `Distiller`) |
| [5.17](downstream-fork-seam-recipes.md#517-capability-bundle-registration) | `CapabilityBundle` registration and startup cross-validation |

**Independent upstream vertical packages** are not fork overlays or new seam recipes. The reviewed
`fdai-cost-governance` distribution binds one exact ontology profile (pinned to the active release)
and the existing fixed
pantheon without selecting tenant values, deployment state, user access, or autonomy. See the
[FinOps Package Delivery Plan](finops-package-delivery-plan.md) for that upstream lifecycle.
Its static diagram specification and generated assets are upstream documentation artifacts. A fork
syncs them unchanged; they do not add an editable seam or widen the fork boundary.
The protected Cost Governance lifecycle, observation, and independent-review workflows are also
upstream delivery controls. A fork can supply supported package, provider, policy-data, and
deployment inputs, but it does not rename those workflows, relabel local evidence as live, replace
the review receipt definition, alter original-receipt replay semantics, or bypass independent
review. It also does not replace the observation workflow's root lockfile-frozen qualification
toolchain. Before platform authentication and observation, the workflow waits up to 20 minutes for
the `required` CI check on the exact target revision to succeed; a timeout blocks the run.

**Building a new business-object vertical**: a fork that adds a
non-Resource ObjectType lifecycle (architecture-review proposal,
compliance-attestation record, incident-postmortem workflow) has a
stitched-together walkthrough in
[downstream-fork-example-vertical.md](downstream-fork-example-vertical.md).
It uses a generic `GovernanceProposal` example and cross-references
every recipe above in the order they are needed.

**Copy-ready shipped example**: upstream also ships a smaller
end-to-end reference - the **`ops.change-summary`** on-demand
`resource-group` change-summary generator. Six files
(ObjectType `ChangeSummary`, LinkType `summarizes`, ActionType
`ops.publish-change-summary`, rule `ops.change-summary`, Rego,
Markdown template) plus one test file
([`services/core-control-plane/tests/verticals/test_change_summary_example.py`](https://github.com/dotnetpower/fdai/blob/68d2b06b9568f35a92428a00fd1daf81e3261053/_archive/python/services/core-control-plane/tests/verticals/test_change_summary_example.py))
form the minimum working scaffold. Fork copies the six files, renames
to its own business object, and has a green baseline before adding
lifecycle. The walkthrough above shows what grows on top when the
workflow needs reviewers and multi-step approval.

**Extending a contract model (rare)**: the seven domain contract
modules live under [`services/core-control-plane/src/fdai/shared/contracts/models/`](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/crates/contracts/fdai-contracts/src/migrated/workflow_catalog/models.rs)
(`event.py` / `action.py` / `rule.py` / `incident.py` / `ontology.py`
/ `workflow.py` / `document.py`), each re-exported from the package facade. A fork
that legitimately needs a bespoke contract subclasses `ContractBase`
(the public alias of the internal `_Base`) so the four invariants
(`extra=forbid`, `frozen`, `str_strip_whitespace`, `validate_default`)
are inherited without re-declaring `model_config`:

```python
from fdai.shared.contracts.models import ContractBase, SemVer

class ForkAuditNote(ContractBase):
    schema_version: SemVer
    note_text: str
```

The upstream models MUST NOT be edited (they are on the framework
surface guarded by [`check-protected-paths.sh`](../../../scripts/integrity/check-protected-paths.sh));
add a fork submodule under the fork's own package instead.

## 6. Upstream sync procedure

The fork stays healthy by pulling upstream `main` on a schedule
(weekly is a good default). Because a fork never edits `core/` and
never commits customer values, merges are typically clean.

### 6.1 Version-pinning strategy

"Track upstream `main` weekly" is aspirational; in practice a fork
SHOULD pin to a **known-good upstream ref** and advance the pin
deliberately. Two acceptable strategies:

1. **Pin to a tag** (recommended). Upstream cuts semver-adjacent
   tags at milestone boundaries. The fork's `Cargo.toml`
   dependency on the upstream package (if it uses one) or the
   fork's `git subtree` / submodule pointer references that tag.
   Advancing the pin is a reviewed PR: read the upstream CHANGELOG,
   run the fork test suite, then advance.
2. **Pin to a SHA on `upstream/main`** with a stated cadence. Same
   idea, coarser granularity. Suitable while upstream is pre-1.0.

**Breaking Protocol changes**. Any upstream change that alters a
seam Protocol's method signature is treated as a breaking change
even if not tagged as such. The upstream policy is to ship the new
Protocol alongside the old one for one release, then remove the
old; a fork should complete the migration within that window.
Watch `crates/ports/fdai-ports/src/**` and
`services_rs/core-control-plane/src/composition/` diffs on every sync.

### 6.2 Sync workflow

```bash
# One-time setup
git remote add upstream https://github.com/dotnetpower/fdai.git

# Every sync
git fetch upstream --tags
git checkout main
git merge upstream/main            # or rebase - team choice
# Resolve conflicts (usually zero if the fork rule is honored)
./scripts/quality/repository/check-punctuation.sh     # sanity gates
./scripts/quality/localization/check-translations.sh
uv run pytest -q services_rs/core-control-plane/tests/ fork/services_rs/core-control-plane/tests/  # full suite
git push origin main
```

If a merge lands a conflict inside `core/`, that is a signal your
fork has silently violated the hard rule. Revert the fork-side
edit, move the change into your composition root or an adapter, and
re-run the sync.

## 7. Anti-patterns

Hard don'ts. Any of these is a merge-blocker:

- **Committing an Azure tenant id, subscription id, resource name,
  endpoint, or secret** anywhere in the fork. Load them from
  environment or Key Vault via `SecretProvider`. Upstream's
  `check-guids.sh` only catches the `8-4-4-4-12` GUID shape - it
  does not catch customer resource names, hostnames, or bearer
  tokens. The fork MUST layer its own regex gate + an OSS secret
  scanner (see §2 item 4).
- **Modifying files under `crates/core/fdai-domain-core/src/**` or
  `services_rs/core-control-plane/src/composition/` in place**. A fork MUST `import`
  from these modules (that is the whole point of the seams), but
  MUST NOT edit them. Every customization goes through
  `dataclasses.replace()` on a container returned by
  `default_container(...)`. See
  [The one hard rule](#3-the-one-hard-rule).
- **Editing `rule-catalog/schema/**`**. Extend by adding new
  catalog entries under a fork-unique id namespace, not by widening
  the schema.
- **Disabling upstream tests to make a green CI**. If an upstream
  test blocks your fork, that is a signal upstream needs a design
  change - open an issue.
- **Auto-executing a fork-added action without observation mode first**.
  The shadow-before-enforce invariant applies to every fork-added
  ActionType exactly as it does to upstream ones.
- **Contributing back a change that carries customer identity**.
  Every upstream PR from a fork MUST be scrubbed of customer names,
  ids, endpoints, and any private dataset references.
- **Committing a `-ko.md` translation without updating the paired
  English source's `translation_source_sha`**. The upstream
  `check-translations.sh` gate applies to fork-added user-facing
  docs too.

## 8. Where to go next

- [project-structure.md § Customization via Dependency Injection](../architecture/project-structure.md#customization-via-dependency-injection) -
  the DI seam catalog this guide operationalizes.
- [architecture.instructions.md](../../../.github/instructions/architecture.instructions.md) -
  the T0/T1/T2 trust router, quality gate, risk gate, and the
  living-rules discovery loop the fork's rules feed into.
- [coding-conventions.instructions.md](../../../.github/instructions/coding-conventions.instructions.md) -
  safety invariants, shadow-mode default, async-Protocol contracts,
  and the docs-first + docs-after rule the fork inherits.
- [deploy-and-onboard.md](../deployment/deploy-and-onboard.md) - the Azure
  resource inventory a fork provisions (Container Apps, Event Hubs,
  Postgres, Key Vault, ...).
- [prompt-composition.md](../decisioning/prompt-composition.md) - the full design
  of the evolving system prompt (Base + Task Pack + Tool Manifest +
  Operator Memory + Debate).
- [csp-neutrality.md](../architecture/csp-neutrality.md) - how a fork replaces the
  Azure resource layer with an alternative implementation.
- [`docs/runbooks/`](../../runbooks) - the operational procedures a
  fork's on-call runs (exemption workflow, HIL escalation,
  rollback, incident replay). Fork-specific runbooks live under
  `fork/runbooks/` and reference these upstream templates.
- [capability-licensing.md](capability-licensing.md) - how a distribution that
  ships an image activates entitlement: a public key inside the image, a signed
  token in deployment configuration, and availability-only authority. A license
  cannot withdraw read-only capabilities, so a fork can gate what an operator
  may do without ever gating what they can see. Bind tokens to an image digest
  or a deployment; an unbound one works for whoever can read it. The fork supplies
  only its fixed expected `distribution_id` at composition; verification always uses the
  packaged upstream integrity public key, and an environment
  value cannot relabel a token. Core and `fdaictl` reject signed windows longer than 30 elapsed UTC days, while release issuance and inspection use
  their independent Ed25519 verification paths. Issuance writes only to a new
  private output and never replaces an existing token file. Release key inputs
  are bounded nonblocking regular files, and private keys require current-UID
  ownership with mode `0600`. Token files contain the exact canonical token
  without surrounding whitespace or a trailing newline.
- [generic-scope.instructions.md](../../../.github/instructions/generic-scope.instructions.md) -
  the customer-agnostic scope contract every fork honors.

## Upstream changes

| Date | Change | Impact on forks |
|------|--------|-----------------|
| 2026-09-01 | Framework and FrameworkControl registered as Identifiable in `interface-implementations/Identifiable.yaml` | Forks inheriting the ontology catalog gain two advisory object types; no fork customization seam changed. |

## Related docs

| To learn about | Read |
|----------------|------|
| Delivery status and remaining work | [Implementation ledger](../../roadmap-implementation/fork-and-sequencing/downstream-fork-guide.md) |
