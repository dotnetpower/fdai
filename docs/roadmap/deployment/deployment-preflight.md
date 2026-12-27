---
title: Deployment Preflight (feasibility and blocker collection)
---
# Deployment Preflight (feasibility and blocker collection)

Before a deployment runs (`terraform apply`, or a control-plane remediation PR), use
the **deploy-preflight** pass. It collects everything in the target environment that
could block or degrade the deployment, grounds each item in the exact rule that
produced it, and maps it to the concrete lever that clears it. It is the
[what-if verifier](../../../.github/instructions/architecture.instructions.md#llm-quality-gate-required-for-t2)
generalized from a single action to a whole deployment.

This resolves a recurring class of failures - a plan that is correct in isolation
but is rejected by the target subscription's guardrails: a denied resource type,
a blocked package or image source, a missing role assignment, an exhausted quota,
or a dependency that must exist before the resource it supports. Instead of
discovering these one at a time as `terraform apply` fails, the preflight pass
reports them all at once, up front.

> Customer-agnostic: every denylist, blocked host, mirror endpoint, and toggle
> value below is supplied by config or a fork - the upstream ships the machinery
> and generic taxonomy, never a customer's specific guardrail values
> ([generic-scope.instructions.md](../../../.github/instructions/generic-scope.instructions.md)).
> **Status (2026-12-27):** Design only. The Rust code has no preflight analyzer, probes, readiness
> report, or pre-publication gate, and the deployment workflow that ran the Python version is gone.
> `fdaictl run-live-preflight` only confirms that the Azure CLI is signed in, and
> `fdaictl run-runner-preflight` checks DNS and TCP reach of listed hosts. The Terraform toggle
> modules in [`infra/modules/preflight-toggles`](../../../infra/modules/preflight-toggles/README.md)
> exist.

## Where It Sits in the Loop

The design defines two entry points that share one analyzer:
- **Control plane**: before the [executor](../architecture/project-structure.md) emits a
  remediation PR, the analyzer checks that the change would actually land in the
  target scope. A blocking finding degrades the action to `hil` rather than
  opening a PR that would fail policy.
- **Human deploy (shipped)**: the private-runner workflow creates the report before plan
  and binds its evidence digest into exact-plan metadata. PR comment/GitHub Check delivery
  remains a follow-up.

Both paths are **deterministic-first** (T0-flavored): static analysis with no
cloud calls resolves most findings; bounded, read-only live probes confirm the
rest (egress reachability, quota). Nothing in the pass mutates anything.

## Probe Taxonomy

A *probe* inspects a `PreflightTarget` (the scope plus the resource types, egress
hosts, and required links a deployment intends to touch) and returns grounded
findings in one category. The generic catalog:

| Category | Representative blocker | Detection (deterministic-first) |
|----------|------------------------|---------------------------------|
| `policy_guardrail` | disallowed resource types, NSG required, inline disk denied, public IP denied | `terraform plan` JSON re-checked against `policies/` (OPA) + Azure Policy deny simulation (static) |
| `supply_chain_egress` | `docker.io` blocked, PyPI / npm / apt blocked, external base image pull denied | NSG / Firewall / UDR rule analysis (static) + bounded egress reachability probe (live) |
| `identity_rbac` | executor identity lacks a role on the target scope; cannot create a role assignment | scope role-assignment check from the inventory graph (static) |
| `quota_capacity` | SKU / region quota exceeded, zone capacity unavailable | quota lookup (live, cached) |
| `dependency_ordering` | disk before VM, NSG before subnet, private endpoint before resource | ordering violation derived from policy + the module dependency graph (static) |
| `secret_config` | Key Vault reference unresolvable, required secret absent | secret existence / reachability check (static) |

The `policy_guardrail` and `supply_chain_egress` categories are the two the
hardened-network customers hit most: they map directly to the Azure Policy
`deny` guardrails (`Not allowed resource types` / `Allowed resource types`) and
to firewall egress denylists. See
[rule-catalog-collection.md](../rules-and-detection/rule-catalog-collection.md) for how the underlying
rules are sourced.

## Readiness Report

Findings are assembled into one `DeploymentReadinessReport`
([core/deploy_preflight/report.py](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/crates/core/fdai-domain-core/src/migrated/deploy_preflight/report.rs)).
Each finding carries three required parts:

- **evidence** - a CSP-neutral citation of the rule that produced it
  (`policy:<neutral-id>`, `nsg:<neutral-id>/rule:<name>`). A probe that cannot
  cite a source MUST NOT emit a finding; an ungrounded blocker is a defect, the
  same rule the T2 verifier follows.
- **severity** - `blocking` (gates an enforce-mode deploy) or `warning`
  (surfaces but never gates).
- **resolution** - how to clear it, mapped to a concrete lever when possible
  (see the toggle table below).

### Decision Semantics

| Verdict | Meaning |
|---------|---------|
| `clear` | no findings |
| `needs_review` | findings exist but none is blocking (warnings only) |
| `blocked` | at least one blocking finding |

The report always records the **truthful** verdict. Whether that verdict *gates*
a deploy is a separate flag, `blocks_deploy`, which is true only when the pass
ran in `enforce` mode.

### Shadow-First

Every new probe ships in **shadow mode**: it reports blockers truthfully but
`blocks_deploy` stays `false`, so an unproven probe can never wrongly stop a
human deploy on a false positive. A probe is promoted to `enforce` per-category
only after its false-positive rate is measured on the frozen scenario set - the
same promotion discipline the [ActionType contract](../architecture/llm-strategy.md) applies to
autonomous actions.

### Publication Holds

A cleared reassembly is a decision taken at some earlier moment. Before any
remediation proposal is submitted, the gate re-runs the same analyzer on the
accumulated overrides and withholds publication whenever the fresh report cannot
justify it:

| Hold | Cause |
|------|-------|
| `no_applied_toggle` | the loop applied no toggle; the pass is a no-op rather than a rejection |
| `reassembly_escalated` | the loop escalated; a partial reassembly is never submitted |
| `blocking_finding` | the re-verified report still carries a blocking finding |
| `stale_evidence` | the report is outside the freshness window or its timestamp is unusable |
| `scope_drift` | the report or an applied toggle does not bind the expected scope |

Every hold is decided before the first submission, so a withheld pass submits
nothing rather than a partial proposal set, and the truthful verdict gates
publication even in shadow mode where `blocks_deploy` stays false. A verifier
that raises propagates before any submission; the caller routes the pass to
`hil`.

For the PR delivery seam, a separate wrapper re-runs a caller-provided read-only
plan refresh on every publish attempt, including redelivery. It requires the
verified patch SHA-256 to equal the immutable proposed patch, the report scope
to equal the caller's trusted scope, and all required probe categories to be
checked. Missing refresh, changed patch, incomplete coverage, stale evidence,
or a blocker withholds the PR even in shadow mode. The wrapper cannot prove a
provider re-probed by checking a timestamp alone: the caller still owes an
authoritative re-render and read-only reanalysis after source or Inventory
changes. The current PR publisher does not yet bind the refresh to its
subsequent base-branch resolution, so a source change between those operations
remains a live-composition blocker. An unbound wrapper is not a production gate.

The GitHub Checks adapter can annotate an **existing** PR's exact head revision.
It exposes only mode, decision, capped finding count, and checked-category
count; raw scope, evidence, finding text, and caller metadata stay private.
Shadow reports are advisory. A missing adapter or failed Check does not certify
preflight and cannot undo an already opened PR. GitHub does not offer an
atomic create-if-absent Check call across processes; live composition needs
single-writer delivery or a durable lock before claiming distributed
idempotency.

## Blocker to Terraform Toggle Mapping

A report is not just a list of problems; each `terraform_toggle` finding names
the infra sub-module and variable override that makes the deployment comply.
This reuses the existing `infra/modules/<seam>/` + `var.<seam>_kind` selection
pattern ([project-structure.md](../architecture/project-structure.md)), generalized to
resource-provisioning modes so the module output contract stays fixed while its
internal wiring switches:

| Toggle | Values | Effect |
|--------|--------|--------|
| `disk_provisioning` | `inline` \| `attach_existing` | create the VM disk inline vs attach a pre-provisioned disk (`var.existing_disk_ids`) |
| `nsg_provisioning` | `create` \| `byo` | create an NSG vs reference an existing one (`var.existing_nsg_id`), attached as the guardrail requires |
| `registry_source` | `docker_io` \| `acr_mirror` | pull base images from an internal registry mirror instead of `docker.io` |
| `python_index_url` | (string) | point package installs at an internal PyPI mirror / artifact feed |
| `dependency_ordering` | `strict` | split prerequisite resources (disk, NSG, private endpoint) into an ordered apply stage |

The mapping is what makes a denied resource type a non-problem: an inline-disk
deny resolves to `disk_provisioning=attach_existing`, so the plan never emits the
denied operation in the first place. When a resolution is marked `autofix`, the
analyzer may propose the toggle change as a remediation PR without human
judgment; otherwise it emits guidance and routes to review.

## Subsystem Layout

| Piece | Location | Role |
|-------|----------|------|
| Probe seam | [shared/providers/feasibility_probe.py](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/crates/ports/fdai-ports/src/migrated/providers/feasibility_probe.rs) | `FeasibilityProbe` Protocol + finding / target dataclasses |
| Generic probes | [shared/providers/local/feasibility.py](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/crates/ports/fdai-ports/src/migrated/providers/local/feasibility.rs) | deterministic, config-driven upstream defaults (no network) |
| Orchestrator | [core/deploy_preflight/analyzer.py](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/crates/core/fdai-domain-core/src/migrated/deploy_preflight/analyzer.rs) | fan out over probes, assemble the report (fail-closed) |
| Report | [core/deploy_preflight/report.py](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/crates/core/fdai-domain-core/src/migrated/deploy_preflight/report.rs) | the assembled artifact + verdict + `blocks_deploy` |
| Pre-publication gate | [core/deploy_preflight/pre_publication_gate.py](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/crates/core/fdai-domain-core/src/migrated/deploy_preflight/pre_publication_gate.rs) | re-verify before proposal submission; withhold and route to human review |
| PR delivery wrapper | [delivery/deploy_preflight/pr_publication.py](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/services_rs/core-control-plane/src/migrated/fdai/delivery/deploy_preflight/pr_publication.rs) | require an exact-patch refresh before the injected PR publisher |
| GitHub Checks adapter | [delivery/github/preflight_checks.py](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/services_rs/core-control-plane/src/migrated/fdai/delivery/github/preflight_checks.rs) | post a bounded status to an existing PR head, without approval authority |

`core/` sees only the `FeasibilityProbe` Protocol; the probes are injected at the
[composition root](../../../services_rs/core-control-plane/src/) via the
`Container.feasibility_probes` seam. The upstream default binds no probes (the
denylists are customer config); a fork or a live Azure adapter registers its own
without editing `core/`.

## Safety Posture

- **Fail-closed** - a probe that raises propagates; the pass never reports
  `clear` on a partial run. A blocking finding degrades a control-plane action to
  `hil`, never to an ungated auto-action.
- **Read-only** - probes never mutate; the pass is safe to run on every deploy.
- **Idempotent** - findings are ordered deterministically (blocking first, then
  by id), so a re-run over the same inputs produces a byte-identical report.
- **Grounded** - no finding without evidence citing its source rule.
- **Discovery feedback** - recurring blockers across environments (for example,
  every scope blocks `docker.io`) are a signal to the discovery loop to propose a
  new default toggle or rule
  ([architecture.instructions.md § Rule Catalog](../../../.github/instructions/architecture.instructions.md#rule-catalog)).

## Delivery Status

Only the Terraform part exists. `infra/modules/preflight-toggles/` and its disk reference consumer
validate both renderings; the generic root doesn't instantiate the consumer, because resource
ownership and integration stay fork-owned.

The Python version had the probes, the analyzer and report, a read-only Azure check of Policy, quota,
roles, and Key Vault references, and a GitHub Checks publisher. None of it was ported to Rust. To
build this design, start from these parts:

1. **Azure probes**: read-only checks of `deny` policies, Compute quota, the executor's roles, and Key
   Vault references by status only, without printing principal ids or secret values.
2. **Report publishing**: a result on the pull request that the change belongs to.
3. **Environment profile refresh**: a stored profile of the target environment that expires and never
   replaces a fresh check before publication.
4. **Pre-publication gate**: run the same analyzer immediately before a change is published and send
   every unproven case to a person.

## References

- [architecture.instructions.md](../../../.github/instructions/architecture.instructions.md) - control loop, quality gate, safety invariants
- [project-structure.md](../architecture/project-structure.md) - module boundaries, infra sub-module pattern
- [risk-classification.md](../decisioning/risk-classification.md) - how a blocking finding routes to `hil`
- [rule-catalog-collection.md](../rules-and-detection/rule-catalog-collection.md) - where the underlying guardrail rules come from

## Related docs

| To learn about | Read |
|----------------|------|
| Delivery status and remaining work | [Implementation ledger](../../roadmap-implementation/deployment/deployment-preflight.md) |
