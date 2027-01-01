---
title: Action Ontology
---

# Action Ontology

Every FDAI action - whether a rule-fired remediation or an operator-requested ops task - is one instance of an **`ActionType`** entry in the shipped ontology. This document is authoritative for the schema, the trigger axis (`rule_violation` vs `operator_request`), the tier and role ceilings, the live-probe reference, and the **fork-override seams** that let a customer redefine any of these without editing `core/`.

Consumers of this ontology:

- The T0Engine + ActionBuilder ([phase-1](../phases/phase-1-rule-catalog-t0.md)) reads `rollback_contract`, `preconditions`, `stop_conditions`, and `blast_radius` when building a rule-fired action.
- The unified RiskGate + Executor ([execution-model.md](execution-model.md)) reads the tier ceiling, min-role, and execution path to decide **whether** and **how** to run.
  The live-probe reference is catalog-validated but still requires runtime RiskGate integration.
- The operator-console narrator ([operator-console.md](../interfaces/operator-console.md))
  reads `trigger_kind`, `description`, and `argument_schema` when suggesting or executing an ops-flavoured tool call.

Because a single ontology feeds all three, adding a new remediation or a new ops verb is one YAML
file - no branching in the engine, no new executor.

> Customer-agnostic: every ActionType name, parameter, and blast-radius value below is a placeholder or example. A fork adds / overrides
> entries via config
> ([generic-scope.instructions.md](../../../.github/instructions/generic-scope.instructions.md)).

## 1. One ontology, two triggers

The original ActionType set was rule-fired remediation only. The current catalog contains
remediation, ops, governance, and tool entries under the same schema. Operator console pull-direction (§4 of
[operator-console.md](../interfaces/operator-console.md)) needs actions that are
triggered by an **operator's chat request** rather than a rule fire:
"restart this pod", "scale out", "flush the cache". These share the same
safety envelope but a different trigger surface.

The ontology handles both with **one schema plus one axis**. `trigger_kind`
is an object whose `kind` field takes one of three allowed values:

```yaml
trigger_kind:
  kind: rule_violation | operator_request | both
  # rule_violation   - T0/T1/T2 engine matched a rule -> auto proposal
  # operator_request - human via console -> explicit ops
  # both             - same ActionType usable by either path
```

- **`rule_violation`** - the ControlLoop constructs the action from a
  matched rule + finding. The trigger is the T0/T1/T2 verdict.
- **`operator_request`** - the operator-console narrator emits a
  tool_call whose target is this ActionType. The trigger is the
  console session + principal + arguments.
- **`both`** - some actions belong to either surface. For example,
  `ops.restart-service` may be triggered by an operator ("restart this")
  or by a rule (a health-probe fail rule). The ontology entry declares
  the union; runtime picks the path.

Nothing in the schema is trigger-specific except this axis; the
executor, the RiskGate, and the audit contract are the same for both. `ops.revoke-human-access` accepts a bounded `replacement_revisions` map from explicit replacement case IDs to exact revisions. Its dedicated adapter checks complete primary/fallback coverage and other active role demand in shadow mode. Arguments and shadow plans cannot authorize revocation, duty removal, or enforcement; current approval, seven safeguards, and independent promotion/effect evidence remain required.

## 2. Schema

```yaml
schema_version: "1.0.0"
name: string                            # STABLE UNIQUE IDENTIFIER, snake+dot: "ops.restart-service"
                                        # This is the ontology id. Audit refers to it as
                                        # action_type_id; the loader dedupes on it; the
                                        # override overlay file is <name>.yaml (see 7.1).
                                        # (No separate `id` field - `name` already exists on
                                        # every shipped YAML and is the migration-safe key.)
version: semver
category:                               # top-level bucket - a SINGLE value, not a list
                                        # one of: remediation | ops | governance | tool
                                        #   remediation - rule-fired, config-drift-style
                                        #   ops         - operator-requested runtime action
                                        #   governance  - policy / exemption / promotion changes
description: string                     # <= 200 chars, English, no marketing

# --- Operation + interfaces (EXISTING, kept - risk-classification reads these) ---
operation: enum                         # tag | delete | drop | purge | detach | rotate | ...
                                        # risk-classification `destructive` = operation in
                                        # {delete, drop, purge, detach}
interfaces:                             # capability flags on the ActionType
  - ControlPlane | DataPlaneMutating    # risk-classification `data_plane_touched`
  - RequiresInventoryFresh              # risk-classification `graph_stale` input
  - IdempotentByKey | GraphTraversalRequired

# --- Trigger axis (§1) --------------------------------------------------
trigger_kind:                           # one of rule_violation | operator_request | both
  kind: enum
  restrict_to_scenarios: [string, ...]  # optional; narrow which scenarios may fire this

# --- Autonomy + safety (existing, kept exactly as phase-1) --------------
default_mode: shadow                    # NEW ActionType MUST default to shadow
promotion_gate:
  min_shadow_days: int
  min_samples: int
  min_accuracy: float
  max_policy_escapes: int

# --- Execution path (execution-model.md details) ------------------------
execution_path: pr_native | direct_api | pr_manual
                | tool_call
                                        # pr_native → shipped GitOpsPrAdapter (default)
                                        # direct_api → ops-fast-path (Azure ARM call)
                                        # pr_manual → PR with hil label, no auto-merge

# --- Rollback contract (existing) ---------------------------------------
rollback_contract: pr_revert | scripted | pitr | snapshot_restore | state_forward_only
irreversible: bool                       # if true, HIL required regardless of tier

# --- Preconditions + stop conditions (existing) -------------------------
preconditions:
  - kind: graph_fresh_within_seconds
    value: int
  - kind: resource_tag_present
    tag: string
  - ...                                  # existing catalog reused

required_evidence_semantic_refs:          # canonical Property.semantic_id values
  - runtime.vm.power_state               # unresolved matching conflict -> shadow_only

stop_conditions:
  - kind: provider_api_error_streak
    count: int
  - kind: time_box_exceeded_seconds
    seconds: int
  - ...

# --- Blast radius (existing static) -------------------------------------
blast_radius:
  computation: static_enum | graph_derived
  static_bucket: resource | resource_group | subscription
                                        # CSP-neutral bucket, shared with risk-classification.md
  max_affected_resources: int            # graph_derived only

# --- NEW: live-blast probe pointer (TOP-LEVEL; Month 1+; see §6) ---------
live_probe_ref: string                   # optional; e.g. "probes/vm_traffic_last_5m"
                                         # read as ActionType.live_probe_ref by the RiskGate

# --- NEW: tier × role ceilings (execution-model.md §3) ------------------
ceiling_by_tier:
  t0:
    max_autonomy: enforce_auto | enforce_hil | shadow_only
    min_role: reader | contributor | approver | owner
  t1:
    max_autonomy: enforce_auto | enforce_hil | shadow_only
                                         # shipped YAML is bounded by the catalog loader;
                                         # overlays may only lower autonomy
    min_role: contributor | approver | owner
  t2:
    max_autonomy: shadow_only            # catalog loader requires shadow-only;
                                         # a reviewed policy change owns any hard-cap revision
    min_role: approver | owner
# NOTE: min_role uses the ordinary ladder reader<contributor<approver<owner only.
# BreakGlass is OFF-LADDER (a separate Entra group, not nested in Owner) and is never a
# min_role value; it only affects approval eligibility at dispatch (execution-model 2.5).

# --- NEW: prod-vs-non-prod downgrade ------------------------------------
env_scope: prod | non_prod | any        # default: any. `non_prod` = dev-only ActionType
                                        # (prod_downgrade MAY be omitted). `any`/`prod` MUST
                                        # carry a prod_downgrade or inherit the risk-table env
                                        # signal - a missing block never fails open into prod auto.
prod_downgrade:
  mode: enforce_hil | shadow_only        # what "prod" collapses to
  detection_ref: string                  # resolves to the SAME env classifier defined in
                                         # risk-classification.md (Environment Detection); do not
                                         # define a second prod-detection rule here

# --- Arguments (only for operator_request or both) ----------------------
argument_schema:                         # JSON Schema; console renders + validates
  type: object
  properties: {...}
  required: [...]

# --- Semantic planning contract (optional for legacy decode) -----------
semantic:
  target:
    type_ref:                            # exact ObjectType or InterfaceType declaration
      kind: object | interface
      name: Workload
      version: 1.0.0
      declaration_digest: sha256:<hex>
    cardinality: one | set
  parameters:                            # each item uses inline_schema or schema_ref
    - name: replicas
      required: true
      inline_schema: {type: integer, minimum: 1, maximum: 100}
      redaction: audit_safe | redact
  read_sets:                             # bounded query FunctionType references
    - function_ref: {kind: function, name: query.workloads,
                     version: 1.0.0, declaration_digest: sha256:<hex>}
      properties: [replicas]
      max_objects: 100
  submission_criteria:
    - criterion_ref: capacity-within-policy
    - function_ref: {kind: function, name: validate.capacity,
                     version: 1.0.0, declaration_digest: sha256:<hex>}
  planner_ref: {kind: function, name: plan.scale,
                version: 1.0.0, declaration_digest: sha256:<hex>}
  effects:
    - effect_id: scale-command
      kind: provider_command
      operation_ref: provider.scale
      rollback_operation_ref: provider.scale.rollback
      grants_authority: false
  postconditions:
    - postcondition_id: replicas-converged
      kind: property
      observation_ref: property.replicas
      evidence_required: true
      grants_authority: false
  transaction_policy:
    mode: atomic | saga
    lock_scope: target | target_set
    max_affected_objects: 100

# --- Provenance (existing) ---------------------------------------------
provenance:
  source_url: string
  resolved_ref: string                   # git sha / registry version
  content_hash: string                   # sha256
  license: string
  retrieved_at: RFC3339
```

Every shipped ObjectType, LinkType, and ActionType carries this provenance block. `content_hash` is
`sha256:<hex>` over the Pydantic-normalized declaration encoded as canonical JSON without `provenance`.
Catalog loaders recompute it and block startup on mismatch, so edits cannot retain stale evidence.
`resolved_ref` identifies the authored declaration version; `source_url` identifies its reviewable source.

Precondition parameters are typed references, not free-form labels. At catalog load, `link_exists` and
`link_absent` resolve `link_type` against the combined upstream and fork LinkType registry; unknown names block startup.
Each kind carries only its defined parameters; missing required or unrelated parameters are rejected before the risk gate.

Runtime `Action` records preserve the complete ordered `stop_conditions` list, including `threshold`, `window_seconds`, `seconds`, and `count`.
The compatibility shorthand `stop_condition` must equal the first structured condition's `kind`. The Action JSON Schema requires a non-empty structured list;
direct-API and tool-call requests plus audit entries carry that list without flattening it.

A workflow-originated runtime `Action` may also carry `workflow_action` with the exact `process_id`,
`step_id`, and dispatch `proposal_ref`. This lineage is Action metadata, not an ActionType argument,
so strict `argument_schema` validation remains unchanged. The proposal reference proves dispatch
only; an independent outcome receipt is still required before the Process advances.

The `semantic` block is optional so retained v1 YAML and audit fixtures decode unchanged. When the
block is present, it is complete and bounded. References inside an ActionType use
`OntologyDeclarationRef`, which pins declaration kind, name, version, and declaration digest
without embedding the containing release digest recursively. The pure
`compile_action_mutation_plan` function then requires every reference to be an exact member of the
active `OntologyRelease`. It checks that read sets use `query` functions, submission and function
postconditions use `validate` functions, and the planner uses a `plan` function.

Compilation returns only an immutable, proposal-only `MutationPlan` version 2. The signed `plan` FunctionType remains `planner_ref`; optional `operational_plan_ref` binds separate decision lineage into the digest without replacing planner provenance. The compiler applies these checks before it creates the plan identity:

- Canonical arguments contain every required parameter, contain no undeclared parameter, and pass
  each inline JSON Schema. The plan stores a digest of the complete canonical argument object plus
  one binding per supplied parameter. An `audit_safe` binding retains only canonical JSON; a
  `redact` binding retains the value digest and the fixed `<redacted>` projection, never the raw
  value.
- Every declared read set has one content-addressed receipt, and every submission criterion has one
  content-addressed `CriterionResult`. The compiler rejects missing, duplicate, undeclared,
  incomplete, truncated, future-observed, stale, or digest-mismatched receipts. A criterion must
  also pass before a plan can be proposed.
- Forward effects match the exact Cartesian set of declared `effect_id` values and selected target
  ids. Expected effects match the exact `postcondition_id` set and its property, observation, or
  function reference. Provider commands require `command_ref`, and forward and rollback command
  references must equal the declared operation references.
- Reversible actions declare `rollback_operation_ref` for every forward effect, and rollback effects
  cover every `(effect_id, target_id)` pair. An irreversible action is marked in the plan and does
  not invent a rollback for an effect without a declared recovery operation.
- The plan binds transaction mode, lock scope, sorted deterministic target lock keys, and the
  declared maximum affected-object count. Set-cardinality targets require `target_set` locking.

The compiler also validates selected ObjectType or compiled InterfaceType targets and exact target
revisions. When given an existing version 2 plan, it rebuilds the proposal and compares its digest
and content before returning the same plan. Retained version 1 `MutationPlan` payloads still decode
without the version 2 identity fields, but semantic compilation always emits version 2. The
compiler does not call the RiskGate, an agent, an executor, or a provider, and neither an effect nor
a postcondition can declare authority.

`required_evidence_semantic_refs` declares which canonical Property semantics an action relies on.
The catalog rejects unknown refs. An unresolved `EvidenceConflict` lowers only an exact-target
ActionType whose required refs intersect the conflict refs. The current backfill covers VM power
state for start, deallocate, and managed Python execution. Other actions remain unchanged until a
matching authoritative conflict producer exists.

## 3. Category catalog

Four top-level categories. New categories require a doc PR plus a short-form entry in
[architecture.instructions.md](../../../.github/instructions/architecture.instructions.md) so the domain vocabulary stays flat.

### 3.1 `remediation.*`

Remediation and configuration-drift actions. Most are rule-fired; reviewed pilot actions may use an operator request. Currently shipped:

- `remediate.tag-add` and `remediate.subscription-tag-add`
- `remediate.disable-public-access`
- `remediate.right-size`
- `remediate.rotate-secret`
- `remediate.enable-tde`
- `remediate.enable-encryption`
- `remediate.enable-diagnostic-settings`
- `remediate.enable-backup-protection`
- `remediate.enable-zone-redundancy`
- `remediate.enable-rbac`
- `remediate.restrict-network-access` and `remediate.kubernetes-network-policy`
- `remediate.remove-orphan-resource`
- `remediate.set-tls-policy`
- `remediate.enable-purge-protection`
- `remediate.set-retention-policy`
- `remediate.assign-identity`
- `remediate.apply-preflight-toggle`
- `remediate.azure-policy-managed`
- `remediate.right-size-role`
- `remediate.add-waf-rule` - see [Firewall rules against a known vulnerability](#321-firewall-rules-against-a-known-vulnerability)

Default `execution_path: pr_native` (GitOps). A fork MAY override to `direct_api` per action
where the API mutation is a single idempotent call.

### 3.2 `ops.*`

Operator-requested runtime actions. Shipped Day 1:

- `ops.restart-service` - AKS pod restart, App Service restart, Container App revision restart; `ops.rollback-kubernetes-rollout` returns one Deployment to an earlier version that a person names and Kubernetes still keeps, after human approval and a dry run. On AKS, the isolated Executor binds these actions plus `ops.scale-in` and `ops.scale-out` to exact cluster, namespace, kind, UID, and resource-version checks. It applies only safeguard-bound `enforce` commands after server dry-run, and its namespaced identity cannot create resources, read secrets, or mutate another namespace.
- `ops.scale-out` - increase replica count / instance count. MUST declare `cost_impact_monthly`
  (spend-increasing) so the risk-classification cost gate applies ([execution-model.md § 2.8](execution-model.md#28-cost-increasing-ops-actions)).
- `ops.scale-in` - decrease replica count (Approver + live probe).
- `ops.flush-cache` - Redis / CDN cache flush.
- `ops.drain-connection` - drain connections on a load balancer backend.
- `ops.rotate-cert` - rotate a TLS cert (App Gateway / Front Door).
- `ops.failover-primary` - trigger a failover on a replicated resource. MUST declare `cost_impact_monthly` when failover targets a larger tier.
- `ops.switch-t2-proposer-route` - switch one T2 proposer role to a verified secondary route after Heimdall confirms every in-request candidate failed. It stays shadow-first, requires human approval, and restores the prior route when post-switch verification fails.
- `ops.apply-human-access` - plan one reviewed FDAI role-group membership grant. The direct
  adapter remains in observation mode until a separate promotion.
- `ops.revoke-human-access` - hold one role-group membership removal until a reviewed replacement-
  coverage case is available.
- `ops.publish-change-summary` - send a rendered Markdown summary for one resource group and bounded
  time window through the delivery adapter. The non-Resource example pairs `ChangeSummary` with
  `summarizes` in [the vertical scaffold](../fork-and-sequencing/downstream-fork-example-vertical.md).
- `ops.start-vm` / `ops.deallocate-vm` - start or deallocate one Azure VM through the
  development operations gateway; both remain shadow-first with human approval at the shipped T0 ceiling.
- `ops.scale-out` - the development gateway accepts one exact Uniform VM Scale Set and at most one
  added instance per request. FinOps owns the provider call; the server rechecks the configured
  subscription and resource group before issuing the ARM request.
- `ops.upsert-network-rule` / `ops.delete-network-rule` - create, replace, or delete one bounded
  NSG rule through the development operations gateway. Deletion requires Owner-tier approval;
  recovery is a separately governed state-forward action.
- `ops.rollback-container-app` - return one container app to an earlier revision that a person chose. See [An earlier revision of a container app](#322-an-earlier-revision-of-a-container-app).
- `ops.deploy-waf-gateway` - put a closed application gateway with a web application firewall in front of web servers that have none. See [Firewall rules against a known vulnerability](#321-firewall-rules-against-a-known-vulnerability).
- `ops.update-alert-routing` - replace one existing alert destination through an exact provider-neutral plan.
- `ops.set-alert-notification-window` - schedule finite suppression on one existing inert rule.
- `ops.tune-alert-evaluation` - propose one supported threshold, window, or frequency change.
- `ops.restore-alert-configuration` - restore the exact retained baseline under separate recovery authority.

The four [alert-noise actions](../operations/alert-noise-governance.md) use provider-neutral `direct_api` with shadow defaults, Owner-level human approval, state-forward recovery, and independent effect/recovery evidence; with no alert provider mutation adapter registered, an alert-specific route holds them before any generic direct-API fallback.
[Historical R7](../fork-and-sequencing/implementation-plan.md#26-r7---manual-merge-as-a-flag) was not adopted; there is no ActionType `require_manual_merge` field or implicit PR-native substitution.

Resource provisioning is not an operator-request ActionType, with one exception: `ops.deploy-waf-gateway`. FDAI targets environments where infrastructure as code owns resource creation, so any other conversation asking to deploy a model or create a cloud resource is unsupported and submits nothing. The same conversation surface can query authorized inventory for resources that already exist.

**Vertical mapping:** [Verticals](https://github.com/dotnetpower/fdai/tree/000d193ea52fbecc3878015a394f569a2ea1d935/crates/core/fdai-domain-core/src/migrated/verticals) claim tagged actions and reference them through `remediates:`.
`ops.failover-primary` / `ops.restart-service` / `ops.rollback-kubernetes-rollout` / `ops.rollback-container-app` belong to Resilience; `ops.scale-in` / `ops.scale-out` to Cost Governance; `ops.drain-connection` / `ops.rotate-cert` to Change Safety.
`ops.flush-cache` / `ops.publish-change-summary` are cross-vertical operator actions. Azure VM/network gateway bindings do not change ownership.

Ops normally use `execution_path: direct_api` for latency-sensitive work. A fork MAY force `pr_manual`
where compliance requires every runtime change to land as a reviewed diff.

#### 3.2.1 Firewall rules against a known vulnerability

A web application firewall can hold off an attack until the update is installed. Two actions cover this, and the inventory decides which one fits:

| Action | When | What it changes | Undo |
|--------|------|-----------------|------|
| `remediate.add-waf-rule` | An application gateway with a firewall policy stands in front of the servers | Adds the rule to the policy | Removes only the added rule |
| `ops.deploy-waf-gateway` | Nothing stands in front of the servers | One deployment stack with a subnet, a network security group, a public address, a firewall policy with the rule, and a gateway | Deletes the stack, which deletes only its own parts |

- **Rules:** Only rules of the reviewed list `crates/core/fdai-agents/src/waf_rules.json` are used. It is a copy of the pages that Microsoft published, with the address, the version and the day of the copy. No model writes a rule, and a vulnerability outside the list gets a refusal. A new vulnerability needs a reviewed change of this list.
- **Effect:** The person chooses `log` or `block`. A rule that already blocks never becomes weaker. A policy in detection mode blocks nothing, and the chat says so.
- **Closed start:** A new gateway lets in nobody from the internet, and no server and no DNS name changes. The certificate, the opening, the change of the DNS name and the closing of the direct way are later steps of a person. One approval never covers them.
- **Safeguards:** Both actions start in shadow mode, need an approver other than the requester, and take the same dry run, lock, stop, verification and rollback path as every other change. The preview shows the list price of a new gateway.
- **Unknown facts:** The inventory does not show whether IIS runs on a server or which updates it has. The chat says that and gives the command to check it.
- **No approval screen:** The Lite edition shows the rule, its source and the manual steps, and offers no request.

#### 3.2.2 An earlier revision of a container app

After a bad deployment, `ops.rollback-container-app` brings one container app back to an earlier revision. The chat reads the revisions from Azure, because the inventory holds only the newest one, and a person chooses the revision before the request goes to the approver.

| Revision mode of the app | What it changes | Undo |
|--------------------------|-----------------|------|
| Single | Starts a new revision with the settings of the chosen one. The current revision keeps serving until the new one is ready | Starts a new revision with the settings that served before |
| Multiple | Moves all requests to the chosen revision, which has to be active. Labels stay | Restores the earlier division of the requests |

- **Name of the copy:** The name of the new revision holds a short number of the revision that it came from, so the inventory shows the effect to an observer other than the executor.
- **A revision that does not start:** A copy that failed, or that is not ready after 240 seconds, stops the change and starts the undo. The earlier settings then also replace the failed copy.
- **Limits:** An app in the `Labels` mode, an inactive revision in the multiple mode, and a revision that Azure no longer keeps are refused. Secret values and data do not return with a revision.
- **Safeguards:** The action starts in shadow mode, needs an approver other than the requester, and waits until somebody saw its undo work.

### 3.3 `governance.*`

Ontology / catalog / exemption / promotion changes. Eight entries are
authored in the ontology today; **five currently have source dispatchers**
(the other three are catalog-as-code artifacts waiting on or using a PR-native writer):

- `governance.promote-action-type` - apply one exact durable operational-promotion receipt to
  the runtime mode registry for one ActionType. The ActionType remains unchanged in catalog;
  the receipt is bounded by its `promotion_gate`, exact code/catalog revision, scenario set,
  evidence digest, and Owner HIL.
  **Dispatcher shipped:** `OperationalPromotionDirectApiExecutor` behind Thor. Shadow validates
  without mutation; only the HIL-only authority bootstrap supplies enforce mode.
- `governance.promote-effect-model` - apply one exact reviewed `GraphEffectModel` promotion or
  rollback receipt by atomically changing only its active pointer. Owner HIL, exact receipt and
  slot digests, a fresh graph, idempotency, audit, and scripted rollback remain mandatory.
  **Dispatcher shipped:** the assurance-twin graph model promotion provider behind Thor.
- `governance.retire-rule` - remove a rule from the enforce set
  (shadow-only or full retire).
  **Dispatcher: not yet implemented (P2 backlog).**
- `governance.promote-typed-selection-read` - update only the exact qualified read pointer through
  Forseti, Var, Thor, Saga and Vidar; [governed typed-selection read](../interfaces/governed-typed-selection-read.md) owns the source/model/scope, current approval and rollback contract.
- `governance.grant-exemption` - create a time-boxed exemption
  ([rule-governance.md](../rules-and-detection/rule-governance.md)). Existing exemptions are
  authored as JSON under `rule-catalog/exemptions/` and consumed by
  the risk gate via `ExemptionRegistry`; the runtime **create-a-new-
  exemption** operator flow lands with the same P2 PR-native writer.
- `governance.reapply-rule-assignment` - propose reapplying one exact assignment after an exact
  exemption revision reaches its terminal expired state. The scheduled publisher grants no
  authority and broker acceptance is not execution success. T0 requires human approval, and the
  PR-native path must revalidate the terminal exemption and assignment revisions before a reviewed
  catalog diff can restore enforcement.
- `governance.override-ceiling` - operator-side override on the tier
  ceiling for a specific resource / tag scope (fork extension).
  The Python dispatcher was removed. Rust has no writer for it.
- `governance.override-promote-action-type` - apply one attributed operator
  override promotion to the runtime mode registry. It shares the Thor-owned
  direct promotion adapter family with `governance.promote-action-type`, but
  its request is distinct so the registry records `promotion_kind:
  operator_override`, the gate status and evidence digest observed at approval
  time, the operator, the reason, and the Var approval receipt. The ActionType
  requires proof digests for all seven safeguards and an override receipt never
  counts as gate-evidence promotion.
  **Dispatcher shipped:** `OperatorOverridePromotionDirectApiExecutor` behind
  Thor. Shadow validates without mutation; enforce mode requires the governed
  override review through Forseti, Var, Thor, and Saga.

Governance actions are reviewed `pr_native` catalog changes, except the four pointer-promotion
ActionTypes above. Those use `direct_api` only after Owner or active-profile governance HIL and
exact-receipt verification. They change only their registered runtime/read/model pointer,
never catalog data or a managed substrate; no other governance ActionType may use this exception.

### 3.4 `tool.*`

Invoke a registered function (a tool) rather than mutate a substrate.
The ontology-native counterpart of the way an LLM calls a tool: the
executor dispatches through the
[`ToolExecutor`](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/crates/ports/fdai-ports/src/migrated/providers/tool.rs) Protocol
(`ToolCallShadowExecutor`) to a registered function that produces an
**artifact** or a side effect (a document, a message, a ticket). Shipped
example:

- `tool.generate-pdf` - render a PDF document (resilience summary, cost
  report, change audit) from a report template. Rollback is
  `state_forward_only` (delete the produced artifact).
  **Dispatcher: shadow-only** (`RecordingToolExecutor` Day-1 binding; a
  fork binds a live adapter).
- `tool.run-python-on-vm` - stage a validated, content-addressed Python
  artifact on one inventory-selected Linux VM and run it through the
  `VmTaskRunner` provider. The task declares host capabilities such as `gpu`,
  `network`, filesystem access, and child-process creation. The target must
  advertise every required capability. The action accepts an artifact
  reference, never source text or an arbitrary shell command. Shadow mode
  produces a plan; enforce mode uses Azure Managed Run Command after Owner HIL.
  Immutable files are verified again on the guest with SHA-256 before the
  configured non-root account runs the entrypoint under a bounded timeout.

Default `execution_path: tool_call`. In the design, a fork connects a live adapter (an MCP client or
an HTTP callout) behind one executor interface, and an MCP adapter maps one MCP server tool onto one
`tool.*` ActionType. A `tool.*` ActionType is shadow-first with a measurable `promotion_gate` and carries the same seven safeguards as any
mutation ActionType, so a workflow step MAY reference it via `action_type_ref` and inherit them. See [execution-model.md §
5.6](execution-model.md#56-tool-call-tool_call).

A `tool.*` ActionType SHOULD declare a `ceiling_by_tier`. A tool that is reversible, resource-scoped, control-plane, and low-cost matches
the `auto-low-risk` row of the risk-classification table, so **without a ceiling it can be classified `auto` once promoted to enforce** -
fine for an idempotent report render, wrong for a notification or ticket tool. The ceiling caps autonomy at `enforce_hil` regardless of the
table; the shipped `tool.generate-pdf` sets `t0.max_autonomy: enforce_hil` for this reason.

## 4. Trigger surfaces

### 4.1 `rule_violation` (unchanged behaviour)

```
Event → EventIngest → TrustRouter → T0/T1/T2 → Finding →
  ActionBuilder(finding, rule, action_type) → Action → RiskGate → Executor
```

- The rule declares the ActionType via `remediates: <action_type_id>`
  (existing field).
- `ActionBuilder` populates the Action's `params` from the rule's
  `parameters` block.
- The trigger surface is the event bus.

### 4.2 `operator_request` (new)

```
Chat turn → Narrator → tool_call(action_type_id, args) →
  Coordinator validate args against argument_schema →
  RiskGate → Executor
```

- The operator picks the ActionType through a natural-language turn
  translated to a tool_call by the narrator.
- `argument_schema` (JSON Schema on the ActionType) validates the args
  at the coordinator boundary - the console never dispatches an
  ill-formed action to the executor.
- The trigger surface is the operator-console session.

Note: both surfaces meet at the RiskGate (execution-model.md §3). The
ActionType does not know which trigger produced its invocation - only
`trigger_kind` scoping (§1) constrains it.

### 4.3 Three classification axes (how they relate)

Three orthogonal labels describe an action; they are not synonyms:

| Axis | Owner doc | Values | Answers |
|------|-----------|--------|---------|
| `category` | this doc (§3) | remediation / ops / governance | *what kind of change* |
| `trigger_kind` | this doc (§1) | rule_violation / operator_request / both | *who initiates* |
| `side_effect_class` | [operator-console-tool-catalog.md § 3.4](../interfaces/operator-console-tool-catalog.md#34-tool-discovery-contract) | read / simulate / approve / execute / breakglass | *what the console tool does* |

Typical combinations: a `remediation` ActionType is
`trigger_kind=rule_violation` and, when surfaced as a console tool, its
tool is `side_effect_class=execute`; an `ops` ActionType is usually
`trigger_kind=both` with an `execute` tool; a `governance` ActionType is
`trigger_kind=operator_request` and its tool is `approve` or `execute`.
The audit entry (§9) carries all three so analytics can slice on any axis.

### 4.4 Execution authorization vs ontology property ACL

An ontology **property read** is gated by two independent dimensions -
`access_scope` (role rank) AND `purpose_binding` (purpose-set
intersection) - because a read is otherwise a single-gate operation and
data-minimization needs a second axis. Core stores both declarations with the ontology catalog
([`ontology_catalog_sync.rs`](../../../services_rs/core-control-plane/src/ontology_catalog_sync.rs)).

An ActionType **execution** deliberately does NOT carry a `purpose_binding`; its authorization is `ceiling_by_tier.min_role` plus the full
six-axis RiskGate ceiling (risk table, tier cap, static blast, live blast, role, env), the quorum, the HIL gate, and shadow-first promotion.
Execution is therefore gated by strictly more dimensions than a read, not fewer - the asymmetry is intentional, not a missing gate.
Purpose-scoped execution (an operator may run this action only for purpose X) is future scope; it would add a `min_purpose` axis to
`ceiling_by_tier` and a purpose in the dispatch principal, and is not required for the current risk model (critique #30).

## 5. Argument schema (operator_request only)

Rule-fired ActionTypes receive their params from the rule's
`parameters` block; operator-requested ActionTypes receive theirs from
the operator's tool_call arguments and MUST declare an
`argument_schema` JSON Schema so the console can:

1. Render the tool in `list_tools()` with a machine-readable shape.
2. Validate arguments at the coordinator boundary
   ([operator-console.md § 5.2](../interfaces/operator-console-runtime-model.md#52-consoletool)) before
   calling the action.
3. Redact sensitive fields (mark with `x-fdai-redact: true`) at
   the audit-write boundary.

### 5.1 Example - `ops.restart-service`

```yaml
argument_schema:
  type: object
  additionalProperties: false
  required: [target_resource_ref, restart_reason]
  properties:
    target_resource_ref:
      type: string
      description: >-
        CSP-neutral resource id, e.g. "example-rg/aks/cluster/pod-name".
        Grammar is the CSP-neutral inventory resource id defined in
        csp-neutrality.md (Inventory contract); the coordinator validates
        the ref against that grammar before dispatch.
    restart_reason:
      type: string
      minLength: 10
      maxLength: 200
      description: Human-readable justification; recorded in the audit trail.
    grace_period_seconds:
      type: integer
      default: 30
      minimum: 0
      maximum: 300
```

### 5.2 Redaction hints

Redaction is an **allowlist, not a denylist**: every free-text string
property (a `string` with no `enum`, `pattern`, `const`, or `format`
constraint) MUST declare exactly one of two hints, so a field that could
carry a secret or PII can never default to being persisted verbatim:

- `x-fdai-redact: true` - the redactor strips the value before the audit
  write. Valid only on a leaf `string`/`number` property.
- `x-fdai-audit-safe: true` - the author asserts the value is safe to
  persist (a resource ref, a justification, a region name).

A free-text string with neither hint is a fatal load error. A property
MUST NOT set both. Any `x-fdai-*` key other than these two is a fatal
typo guard, so a misspelled `x-fdai-redcat` cannot silently fail to
redact a secret. Constrained strings (enum/pattern/format) and
non-string types need no hint.

```yaml
properties:
  temp_admin_password:
    type: string
    x-fdai-redact: true       # never persisted verbatim
  restart_reason:
    type: string
    minLength: 10
    x-fdai-audit-safe: true   # justification is safe to keep
```

The loader collects every `x-fdai-redact` path into a set exposed by
`argument_schema_redaction_paths(action_type)`; the audit redactor strips
those paths before an `operator_request` argument blob is persisted to the
append-only log.

## 6. Live blast probe (§6 of execution-model.md, Month 1+)

Static `blast_radius` alone is coarse - the same "delete storage
account" mutation can be trivial on a dead resource and catastrophic on
a live one. Month 1 adds a **live_probe_ref** field on ActionType so
the RiskGate can consult a probe before deciding.

```yaml
live_probe_ref: probes/vm_traffic_last_5m
```

- Probes are declared as YAML under
  [`rule-catalog/probes/`](../../../rule-catalog/probes) - one file per
  probe id.
- Each probe declares the input (target resource ref), the query
  (Azure Monitor KQL / Metric API / ARG), and the interpretation
  function (`quiet | active | overloaded`).
- The target `RiskGate` integration calls the probe and combines the answer with the static
  ceiling (see [execution-model.md § 4](execution-model.md#4-live-blast-probe)).

Probes are opt-in per ActionType and per environment. A fork ships
its own probes; the upstream catalog ships a small starter set (VM
traffic, storage access log, load-balancer backend health).

## 7. Fork override seams

> **Status (2026-12-27):** Design only. Core reads action types only from
> `rule-catalog/action-types/`. No Rust code reads an override file, an override variable, an
> override policy, or the `rule-catalog/action-types-custom/` directory.

Everything above is data. A fork MUST be able to redefine any axis
without editing Core or the upstream YAMLs. The design has
four override channels:

### 7.1 File-based overlay

- Upstream ships `rule-catalog/action-types/<name>.yaml`.
- A fork places `rule-catalog/action-types-overrides/<name>.yaml` with a
  strict subset of fields to override.
- The loader merges upstream + overrides at startup with **key-by-key
  precedence** (overrides win); a missing overrides field falls back to
  upstream. An overlay whose `name` has no matching upstream ActionType
  is a fatal load error - the overlay layer only *tightens* an existing
  ActionType, it can never introduce one. A fork that adds a **new**
  ActionType ships it under `rule-catalog/action-types-custom/` and
  concatenates that root instead (see 7.6).
- Every merge writes an audit entry
  (`action_kind=catalog.load.action_type_overlay`) so a promoted
  override is traceable.

```yaml
# example: fork tightens tag-add on prod
# path: rule-catalog/action-types-overrides/<name>.yaml
name: remediate.tag-add
ceiling_by_tier:
  t0:
    max_autonomy: enforce_hil      # upstream had enforce_auto; fork downgrades
prod_downgrade:
  mode: shadow_only
```

### 7.2 Policy-as-code overlay

- Rego policies under `policies/<action-type-package>/` can compute a per-invocation
  override, e.g. "on Friday afternoon downgrade every enforce_auto to
  enforce_hil" (change freeze).
- The RiskGate evaluates the policy after the file overlay - Rego wins
  when both express something for the same axis.

### 7.3 Config-driven overlay

- Env-var toggles for coarse switches (feature-flag style):
  `FDAI_OVERRIDE_ACTION_TYPE_<id>_MAX_AUTONOMY=shadow_only`.
- **Downgrade-only**: the value MUST be `shadow_only` or `enforce_hil`,
  never `enforce_auto` - a config toggle can only lower autonomy, never
  raise it (the same never-raise rule as every other overlay).
- **Always audited**: applying a config override writes an audit entry
  (`action_kind=catalog.override.config`) with the env-var name and the
  resolved value, so an emergency downgrade is never silent.
- Rare; documented for emergency downgrades where a Rego re-deploy is
  too slow.

### 7.4 Runtime override (chat)

- An Approver / Owner in the operator console can call
  `governance.override-ceiling` with a bounded scope
  (`resource_group=X, until=YYYY-MM-DDT..Z`). This writes a
  Rego policy fragment under `policies/<action-type-package>/` via `pr_native`
  (audited).
- Time-boxed; auto-expiry ships with the existing exemption workflow
  ([rule-governance.md](../rules-and-detection/rule-governance.md)).

### 7.5 Precedence

When multiple overlays speak to the same axis, precedence is:

1. Config-driven override (env var, §7.3) - emergency break-glass, most
   specific and most urgent; downgrade-only and always audited.
2. Runtime override (Rego fragment, chat-authored, time-boxed) - most
   specific steady-state, most recent.
3. Rego policy (`policies/<action-type-package>/`) - operator-authored steady
   state.
4. File overlay (`rule-catalog/action-types-overrides/`) - fork
   compile-time.
5. Upstream YAML (`rule-catalog/action-types/`) - repository default.

Every layer is downgrade-only (never raises autonomy), so precedence
decides *which* downgrade wins, never whether autonomy is raised. The
RiskGate resolves in that order and records the winning overlay layer on
the audit entry.

### 7.6 New ActionType additions (separate root)

The four channels above only *modify* a shipped ActionType. Adding a
**brand-new** ActionType is not an override and does not participate in
the 7.5 precedence chain. A fork ships the new ActionType under
`rule-catalog/action-types-custom/` (upstream keeps that directory empty
apart from a `.yaml.example` template) and loads it as a second catalog
root concatenated with the upstream catalog.


A duplicate `name` across the two roots is a fatal load error, so an
addition can never silently shadow an upstream ActionType (shadowing is
what the 7.1 overlay layer is for). See
[../../rule-catalog/action-types-custom/README.md](../../../rule-catalog/action-types-custom/README.md).

## 8. Loader + validation

> **Status (2026-12-27):** The Python loader ran the checks below. The Rust readers
> ([`catalog_materializer.rs`](../../../services_rs/core-control-plane/src/catalog_materializer.rs)
> and [`ontology_catalog_sync.rs`](../../../services_rs/core-control-plane/src/ontology_catalog_sync.rs))
> store the declarations and run none of them, so a review has to catch these mistakes.
>
> **Status (2027-01-01):** Core also writes each ActionType, PolicyArtifact, framework control and
> signal type as an ontology node at every start, with the links from the rules
> ([`catalog_declarations.rs`](../../../services_rs/core-control-plane/src/catalog_declarations.rs)).
> A link without both ends stops the load. An entry that left the catalog stays and carries
> `retired: true`, because past runs still refer to it.

- Cross-checks of every load:
  - Every `remediates:` on a rule points to a loaded ActionType.
  - Every `check_logic.reference` under `policies/` resolves to a real
    file.
- New Day-1 cross-checks:
  - `trigger_kind = rule_violation | both` → at least one shipped rule
    references it, otherwise the loader logs a "dangling
    remediation-only ActionType" warning (not fatal - fork may enable
    later).
  - `trigger_kind = operator_request | both` → `argument_schema` MUST
    be non-empty. Missing schema is a fatal load error.
  - `ceiling_by_tier.t2.max_autonomy` MUST be `shadow_only` in the
    catalog (loader-enforced, fatal otherwise). T2 is additionally
    hard-capped to shadow-only inside the ceiling module
    (`_TIER_HARD_CAP`), so a stray YAML value would be capped at runtime
    anyway; rejecting it at load keeps author intent honest. Raising T2
    is an operator-authored **Rego overlay** that lifts the hard cap
    (`policies/<action-type-package>/`), never a YAML ceiling - this avoids any
    brittle name-scan of Rego text at load time.
  - `live_probe_ref` -> the referenced probe MUST exist under
    `rule-catalog/probes/` (or under a fork-only path). Missing probe
    is fatal. The upstream probe catalog now ships VM traffic, storage access,
    load-balancer health, and blast-radius descriptors; `ops.restart-service`
    and `ops.scale-in` bind `vm_traffic_last_5m`.
  - Every `argument_schema` property flagged `x-fdai-redact: true`
    MUST be a leaf `string`/`number`; the loader collects the redaction
    path set and hands it to the audit redactor so the value never lands
    verbatim (§5.2). Any unknown `x-fdai-*` extension key is a fatal
    load error (typo guard, so a misspelled redact hint cannot silently
    leak a secret).
- Catalog-entry policy (fatal, `load_action_type_catalog` only):
  safety-critical fields that the JSON Schema leaves optional for the
  Day-1 backfill (§10) MUST be present on a real catalog entry. A
  missing field is a fatal load error, not a silent inheritance of a
  permissive default:
  - `category`, `trigger_kind`, `execution_path`, and `blast_radius`
    MUST be declared.
  - `ceiling_by_tier` MUST declare all three tiers (`t0`, `t1`, `t2`).
  - `argument_schema`, when present, MUST set `type: object` and
    `additionalProperties: false` so the console can never pass an
    unspecified argument.
  - `operation: drop` or `operation: purge` (both destroy data or
    schema) MUST declare the `DataPlaneMutating` interface, so the risk
    gate applies the data-plane HIL gate. Omitting it would silently
    downgrade the risk classification.
  - Two ActionType names that differ only by separator or case
    (`ops.restart-service` vs `ops.restart_service`) are rejected as a
    typo-squatting hazard: the file-overlay layer matches by exact name,
    so a near-miss would silently become a phantom custom ActionType.
  - Every `trigger_kind.restrict_to_scenarios` entry MUST be a non-empty
    scenario id.
- Risk-table fail-close (`load_risk_table`): the single `default` rule in
  `risk-classification.yaml` MUST NOT be `auto`. An unmatched event fails
  toward safety (`hil` or `deny`), which is what makes an `env_scope: any`
  ActionType safe to defer prod handling to the table (§2) - the
  `hil-prod` rule plus this non-auto default together guarantee a prod
  event never auto-executes just because the ActionType omitted a
  `prod_downgrade`.
  This gate runs only on the real catalog roots (upstream +
  `action-types-custom/`); `load_action_type_from_mapping` stays
  permissive so a unit-test model fixture needs only the pydantic-
  required fields. An ActionType that reaches the RiskGate with no
  `blast_radius` (only possible for a hand-built model in a test or fork
  adapter) caps the static-blast axis at `enforce_hil`, never
  `enforce_auto` - an unknown impact surface fails closed.

## 9. Audit contract

Every action dispatch (rule-fired or operator-fired) writes an audit
entry with the ActionType metadata attached:

```json
{
  "action_kind": "action.dispatch",
  "action_type_id": "ops.restart-service",
  "category": "ops",
  "trigger_kind": "operator_request",
  "side_effect_class": "execute",
  "principal": {...},
  "arguments": {...},
  "arguments_redacted": [...],
  "resolved_ceiling": { "...": "full 6-axis + risk_table block per execution-model.md 8" },
  "risk_decision": "hil",
  "quorum": 1,
  "mode": "enforce",
  "execution_path": "direct_api",
  "started_at": "...",
  ...
}
```

The `resolved_ceiling` block is the readable proof of how the
risk-classification table + 6 axes combined to reach the decision; its
exact shape (including the `risk_table` axis and `quorum`) is authoritative
in [execution-model.md § 8](execution-model.md#8-resolved_ceiling-audit-block).
A future overlay change never breaks past audit entries because the
ceiling that was in effect at dispatch time is recorded verbatim.
## 10. Design boundaries and lifecycle

The design boundaries, lifecycle rules, and consumer implementation status now live in
[Action Ontology Lifecycle](action-ontology-lifecycle.md).

## 11. Related docs

- [execution-model.md](execution-model.md) - consumes this ontology; the
  RiskGate + Executor + live-probe combinator.
- [operator-console.md](../interfaces/operator-console.md) - operator-request
  trigger surface; tool schema is `argument_schema`.
- [rule-governance.md](../rules-and-detection/rule-governance.md) - how ActionType promotions,
  retirements, and overrides flow through the catalog PR pipeline.
- [phase-1-rule-catalog-t0.md](../phases/phase-1-rule-catalog-t0.md) -
  original ActionType introduction and rule → ActionType dispatch.
- [security-and-identity.md](../architecture/security-and-identity.md) - safety
  invariants and identity contract every action inherits.

## Related docs

| To learn about | Read |
|----------------|------|
| Delivery status and remaining work | [Implementation ledger](../../roadmap-implementation/decisioning/action-ontology.md) |
