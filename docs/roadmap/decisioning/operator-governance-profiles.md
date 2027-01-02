---
title: Operator Governance Profiles
---
# Operator Governance Profiles

This document defines how an installation approves actions, promotes capabilities, and administers
approval and admission policy when one person or several people operate it. It owns the
single-operator production profile, attributed operator override promotion, and policy
administration in FDAI Console.

> **Status (2026-12-27):** Mostly target design. The Rust runtime has only the multi-operator rule:
> nobody approves their own request, and a change that nobody can undo needs two people. A restart needs one
> approver, and an owner can let the person who asked for the restart be that approver. An owner can
> turn on real changes for each action type in the Console. The single-operator production profile,
> the full-authority development profile, single-operator standing authorization, and policy
> administration through revisions existed in Python and have no Rust version. Terraform refuses the
> approval-profile and development-profile settings, because no service reads them. The
> [implementation ledger](../../roadmap-implementation/decisioning/operator-governance-profiles.md)
> holds the earlier records. [ADR-0003](../architecture/decisions/0003-hub-managed-lifecycle-and-operator-governance.md)
> records the decisions.
>
> **Safety focus:** No profile in this document changes risk classes, A4 denial, the seven
> safeguards, independent effect verification, or the separation of the approval principal (Var)
> from the executor (Thor). A profile's action-approval quorum does not waive the independent
> review required for human access-role requests; their additional reviewer note may be omitted,
> but a requester cannot decide their own request.

## Design at a glance
An Owner-only discussion request does not select a governance profile or inherit mutation
authority. Independent `agent-discussion-read` admission requires the current retained human
receipt and a separate exact-installation read grant; its result cannot approve, promote or
execute. Conversation mode and model-tier selection never replace these gates.


| Concern | Decision |
|---------|----------|
| Approval profiles | Multi-operator by default, single-operator production, and single-operator development (full-authority) |
| Single operator | One named operator satisfies every requester, approver, reviewer, and quorum requirement. The audit records the original quorum and an effective quorum of one. |
| Standing authorization | The single operator can approve it when they hold both the service-owner and Owner roles |
| Promotion | Evidence-gated by default. An authorized operator may also record an attributed override. |
| Policy administration | Approval and admission (OPA/Rego) policy is edited in FDAI Console and stored as immutable revisions |
| Hard bounds | Constitutional hard constraints and Release maximums can't be relaxed |

## Design and critique

**Initial design:** Keep the two-person rule for standing authorization, promote only after the
gate passes, and change policy only through signed bundles reviewed in Git.

**Critique:**

- Most installations have one operator, so two-person standing authorization is unusable there.
- Operators accept risk for their own installation and need to decide when a capability runs.
- Git-only policy changes are too slow for routine adjustments.
- Plain self-approval, however, would blur the line with the development profile and hide the
  reduced separation of duties.

**Revised contract:** Each profile is selected explicitly, the audit records the reduced quorum
honestly, overrides stay visible and recallable, and policy edits stay inside hard bounds.

## Approval profiles

| Profile | Selected by | Scope | Approver | Effective quorum | Standing authorization (A3-E) | Category denial |
|---------|-------------|-------|----------|------------------|-------------------------------|-----------------|
| Multi-operator | Default | Installation | Distinct humans. The requester is ineligible. | Configured, and at least two for irreversible actions | At least two distinct humans, including the service owner and an Owner | Unchanged |
| Single-operator production | Approval policy revision that names one operator | One installation | The named operator | One, with the original quorum recorded | The named operator, holding both roles | Unchanged. A4 still denies. |
| Single-operator development | Reviewed deployment configuration with an exact test scope and expiry | Dedicated test scope | The sole Owner | One, with the original quorum recorded | Not needed | No categorical prohibition |

Source AKS deployment selects the development profile only from one private reviewed file, derives
the distinct executor principal from that file, and validates its exact target and source revision.
Omission preserves the ordinary or retained path. Removing a retained profile requires the
explicit `--clear-development-profile` application plan.

Core composes the configured logical resource lock for either the independent global enforce
selection or an already-selected development binding. The same binding instance reaches the
Pantheon. Constructing this safety dependency doesn't enable global enforce or grant execution.
Missing durable rollback executors, a non-distributed lock or other required safety bindings
still fail closed; a selected profile isn't evidence of a successful governed action.

[Risk Classification](risk-classification.md) owns the development profile.
[Escalation and Standing Authority](escalation-and-standing-authority.md) owns the standing
authorization contract that both production profiles use.

## Single-operator production profile

### Selection

- An approval policy revision declares `approval_profile: single-operator-production` and binds
  one normalized human principal from Microsoft Entra ID as the installation operator.
- Runtime composition reads the active immutable `ApprovalProfileRevision` from Mimir's
  policy-administration activation pointer when one exists. `FDAI_APPROVAL_PROFILE_JSON` and
  `FDAI_APPROVAL_PROFILE_PATH` remain bootstrap-only fallbacks for an installation that has not yet
  activated an approval policy revision. The pointer wins over a valid but different bootstrap
  profile, and FDAI logs and audits the mismatch by revision id and digest.
- `policy_digest` is content-addressed: it equals `sha256:` plus the SHA-256 of the canonical JSON,
  using sorted keys and compact separators, for `revision_id`, `approval_profile`,
  `executor_principal`, `effective_from`, and `operator_principal`. Malformed input, unknown
  fields, a missing or mismatched digest, a not-yet-effective `effective_from`, a named operator
  that equals the executor principal, or configuring it together with the full-authority
  development profile fails closed. When no active revision or bootstrap revision is supplied, FDAI
  uses the multi-operator default. HIL parks retain the revision that was active when the decision
  started, so later activation changes do not rewrite in-flight approval rules.
- Replay of an older stored approval revision requires Mimir's activation-history record for that
  exact revision and profile digest. A submitted but unapproved policy revision is not enough to
  reduce quorum, even if its immutable revision record exists.
- A change into or out of the profile follows the governance rule of the active profile. Moving
  from multi-operator to single-operator needs the multi-operator governance quorum. The single
  operator can move the installation back to multi-operator.

### What the operator can do

- Satisfy the requester, approver, reviewer, and quorum requirement of every approval in the
  installation.
- Approve a standing authorization when they hold the service-owner and Owner roles. The
  `standing-authority-promotion` change class accepts their single Owner approval as a recorded
  self-review with original quorum two and effective quorum one. Every installation governance
  change class follows the same named-operator and effective-quorum-one rule, while retaining
  its required capabilities, Owner-tier checks, exact revision, fresh phishing-resistant
  authentication, and a distinct executor. The active installation policy supplies the profile;
  a proposed policy cannot authorize its own transition. Repository source review instead
  follows GitHub branch protection, not an installation profile or mandatory Entra verifier App.
- Promote with an attributed override and administer policy, as described in the next sections.

### What stays the same

- Each approval needs fresh phishing-resistant authentication and explicit confirmation of the
  exact action, target, revision, scope, and dry-run digest.
- Var and Thor stay distinct principals, and the operator never receives the executor credential.
- Risk classes and A4 denial still apply. An irreversible action still needs current approval for
  each execution and never qualifies for standing authorization. Chaos injection never runs under
  standing authorization.
- The seven safeguards, independent effect verification, and append-only audit still apply.
- Post-action review is still required. The audit records it as a self-review.

Audit entries carry `approval_profile`, `original_quorum`, `effective_quorum`, the operator
principal, and `self_review`, so a reviewer can always see the reduced separation of duties.

Live conversation progress, including the `semantic-model-call-progress` records registered with the
shared contract schemas, is presentation only under every profile. It never counts as an approval,
a review, a confirmation, or a quorum member.

The [private document-intent SDK](../rules-and-detection/document-declared-intent-projection.md) has a separate non-action exact-diff review contract. Its source-specific approval and closed wire
validation neither revise `ApprovalProfileRevision` nor grant action, standing-authorization, or
promotion authority. The SDK's local independent-review evidence does not qualify an installation's
selected profile; profile-aware product integration remains unqualified. Normal action profiles,
risk classes, safeguards, and approval rules are unchanged.

## Attributed operator override promotion

An installation operator with the promotion role may move an ActionType or Workflow from shadow
mode to enforce mode before its promotion gate passes. In the multi-operator profile, the
override follows the profile's governance quorum.

- **Preconditions:** The capability is registered and structurally valid. It declares all seven
  safeguards, including either a rollback or bounded recovery path, isn't under a capability
  recall, and stays inside the Release's maximum mode. A Workflow composes only registered
  ActionTypes.
- **Path:** The override is a `governance` ActionType request that travels the normal typed
  pipeline. Forseti judges it, the operator's approval satisfies Var under the active profile, Thor
  applies the registry change, and Saga audits it.
- **Record:** The promotion registry stores `promotion_kind: operator_override`, the
  operator-attested gate status at that time (passed, failed, or insufficient evidence) with its
  evidence digest, the operator, the time, and a reason when the operator gave one. Every surface that shows the mode marks
  it as an operator override and labels the gate snapshot as operator-attested unless an independent
  gate-evidence store verified it.
- **Runtime effect:** Promotion stays an upper bound. The risk gate, approval policy, and every
  per-execution check still apply.
- **Precedence:** Automatic regression demotion and a vendor capability recall override the
  promotion. A recalled capability can't be promoted again until a later Release lifts the recall.
  The Operator projection reads the separate durable recall record, validates its ActionType
  identity, and the Console shows the active recall and reason beside the forced `shadow` mode.
- **Evidence:** An override receipt never counts as promotion evidence for another installation,
  for upstream claims, or for production readiness.

### What the Console does today

On **Automation review**, an Owner can turn on one action before its conditions are met. The form first shows the reviewed
proposals, the agreement, the days of observation, and the conditions that are skipped. Core stores
`promotion_kind: operator_override` with these numbers, and the audit log gets `governance.action_mode_override`. The list,
the details, and the reports mark the action until it returns to observe only, which an Owner can do at any time. An action
that this version can't perform stays off.

A real change that goes wrong returns its action to observe only, before the change is undone. This goes before every Owner
decision, and it also applies to an action that met its conditions. It counts when the resource gets worse, the result isn't
seen, the change fails after it reached the resource, or the undo fails. A request that the dry run or Azure turned away
changed nothing, so it doesn't count, and the planned undo of a drill doesn't count either. The audit log gets
`governance.action_mode_returned` with the cause, and the alert about the change says that its action only observes again.
One change does this once. An Owner can turn the action on again, and the form repeats the cause first. It also says when
people refused more proposals than the limit allows.

Mimir returns the action, and Mimir can be late or fail. Until the event is handled, Thor starts no other approved change of
the same action. Such a run is `held` with `a_change_that_went_wrong_is_not_handled_yet`, and other actions go on. When Mimir
has handled the event, the run ends as `superseded`. After about half an hour of failures the event is set aside, and a person
sends it again with **Try again** in Automation review. Turning the action on again doesn't release the run, so the return is
never skipped. A run that waits longer than its approval is valid ends as `expired`.

Two parts of the contract aren't built. One Owner is enough in every profile, without a quorum. The Rust runtime has no
record of a recalled capability.

## Policy administration in FDAI Console

### Add-on and roles

A new product add-on, `policy-administration`, requires the `read-only-console` and
`enterprise-identity-governance` add-ons. Selecting it grants no authority. The customer assigns a
`policy-admin` App Role to the people who may edit policy. FDAI Console submits typed
policy-revision requests through the Operator API, which authenticates the principal and forwards
each request as a typed event. Mimir, the single writer of Policy, validates and activates every
revision. The Operator API never writes the policy store and never judges or executes a
managed-resource action.

### Editable policy

| Policy | Examples | Limit |
|--------|----------|-------|
| Approval policy | Approval profile, approver groups, quorum, escalation ladder rungs and deadlines | Quorum can't go below the catalog minimum in the multi-operator profile |
| Admission (OPA/Rego) policy | Installation rules that deny an ActionType, require approval, or allow it by scope, tag, time, or environment | Can't exceed the Release maximum for an ActionType |

Detection Rule activation isn't editable policy here. A Rule is activated through the separate Rule
activation flow, and that activation generation is what Forseti's baseline evaluation and
[framework Rule evidence](../rules-and-detection/framework-rule-evidence.md) pin. A policy revision
never changes which Rules T0 evaluates.

### Validation and activation

1. The Operator API authenticates the principal, checks the `policy-admin` role and fresh
   authentication, and publishes a typed policy-revision request.
2. Mimir validates the schema, compiles the Rego in a restricted profile with bounded built-ins, no
   network access, and resource limits, and runs the policy tests that ship with the Release.
3. Mimir rejects any revision that exceeds a Release maximum for an ActionType.
4. In the multi-operator profile, a relaxing revision waits for the profile's governance quorum
   through Var, and a tightening revision applies immediately. In the single-operator production
   profile, every valid revision applies immediately.
5. Mimir stores the revision as immutable and content-addressed, signs it with a non-exportable
   installation policy key in Key Vault, and publishes it. The revision applies only to decisions
   that start after activation. Decisions already in flight keep their pinned policy digest for
   replay.
6. Saga records the author, diff digest, and validation results.
7. A rollback selects an earlier revision and creates a new revision with the same content.
   For approval profiles, the per-Mimir-revision activation history remains append-only, while the
   `policy_activation_history:approval-profile:<policy_digest>` index repoints to the newest
   activated Mimir revision that carries the same approval-profile document digest.

Validation catches mistakes early, but it doesn't prove that arbitrary Rego is safe. The bound comes
from evaluation order instead. Core evaluates operator policy as one input and then applies the
constitutional hard constraints on its own: the seven safeguards, A4 denial, tenant and identity
boundaries, approver and executor separation, per-execution approval for irreversible actions, and
the Chaos rules. The combination never raises an outcome past those constraints or past a Release
maximum, so a revision can relax installation policy only inside them.

### Release ceiling source boundary

The default runtime source reports an unavailable maximum (`None`), not an authenticated
`shadow` maximum. Mimir still accepts observation-only requests and rejects an `enforce` request
with `release_maximum_unavailable`. A verified source that actually declares `shadow` instead
rejects the same request with `release_maximum_exceeded`.

**Design and critique:** A reader for a signed manifest alone would be insufficient. The existing
`fdai_lifecycle_agent.inputs.verify_release` authenticates the artifact named by a Plan, not the
Release currently installed in Core. The lifecycle agent's local state records Plan outcomes, not
an authenticated active-Release pointer. Local Release Hub exports are development catalog
inputs, not the production root, snapshot, timestamp, and recall-sequence contract described in
[Lifecycle Releases and Channels](../deployment/lifecycle-releases-and-channels.md#catalog-integrity).
The revised boundary therefore retains explicit unavailability until an installed-Release binding
and current recall metadata can be verified through their owning contracts. Policy signatures,
entitlements, offline checksum signatures, author-selected mode maps, and a historical signed
manifest do not substitute for that source. No new trust root or Release Hub behavior is introduced.

A Release upgrade re-validates every active revision against the new baseline inside the
installation. The installation reports a signed result that contains no policy content. If a
revision no longer compiles or exceeds a new maximum, the Hub holds the upgrade as a failed
constraint until the operator updates the revision.

## Data model

| Table | Key | Purpose | Time fields | Mutability |
|-------|-----|---------|-------------|------------|
| `approval_profile_revision` | `revision_id` | Profile, operator principal, author, digest | `effective_from`, `recorded_at` | Append-only |
| `policy_revision` | `revision_id` | Kind, content reference, digest, signature, parent, author, validation result | `created_at`, `activated_at` | Append-only |
| `policy_activation` | `policy_kind` | Current revision pointer with compare-and-set | `activated_at` | Revisioned |
| `promotion_record` | `record_id` | Capability, mode, `promotion_kind`, gate status, evidence digest, actor, reason | `recorded_at` | Append-only |

These tables live in the installation's PostgreSQL database. Mimir is the single writer of
`policy_revision` and `policy_activation`, and Thor writes `promotion_record` through the
`governance` ActionType. The Lifecycle Hub sees only digests.

The deployment profile's PostgreSQL SKU is an operational capacity input, not a governance
profile, approval, risk, promotion, or authority selector. Changing its implicit source-install
default from Burstable to `GP_Standard_D4ads_v5` leaves every operator-governance binding
unchanged.

## Honest limits

- The approval profile, the quorum reduction, and the operator policy input exist as Core decision
  rules in `fdai.core.risk_gate.approval_profile` and `evaluate_execution_authority`. Forseti, Var,
  the HIL resume coordinator, and the Operator API pass the active profile revision for HIL
  approvals. Core selects the active approval profile from Mimir's approval policy-administration
  activation pointer. `FDAI_APPROVAL_PROFILE_JSON` or `FDAI_APPROVAL_PROFILE_PATH` remains only a
  bootstrap fallback when no pointer exists; a malformed pointer fails closed, and a
  pointer/bootstrap mismatch is logged and audited. Deployed Core can receive a reviewed approval
  profile through the protected service deployment input. Revisions use the StateStore convention;
  no dedicated `approval_profile_revision` or `policy_revision` table exists yet. A raw-ingress
  rejection remains outside profile selection and approval evidence; runtime diagnostics retain
  only its bounded reason code, field, and payload digest.
- The standing-authorization schema and evaluator, and the governance review authority for the
  `standing-authority-promotion` and `operator-override-promotion` change classes, accept one
  approval only under the single-operator production profile.
- The promotion registry records `promotion_kind`, honors capability recall, and accepts an
  override only after an injected verifier confirms the Var approval receipt. The
  `governance.override-promote-action-type` path produces and verifies that receipt through the
  governed direct-API promotion adapter. A retained governed production receipt still remains open.
- The global kill switch is an authority-lowering command outside ActionType promotion and policy
  revision. The Operator requires fresh human Owner or BreakGlass authentication, signs the exact
  command as an Operator request receipt, and publishes `operator.kill-switch.requests`. Var
  verifies the receipt and replay fence before the Core state-and-audit compare-and-set. HTTP
  `202` is publication acceptance; the authorized readback surface and retained deployment drill
  remain open.
- The `policy-administration` add-on, the Operator API policy-revision route, Mimir's validation
  and activation path, and the product-profile composition gate are implemented. The add-on requires
  `read-only-console` and `enterprise-identity-governance`, and grants no authority by itself. The
  Operator route exists only when the selected product profile includes the add-on, requires a
  `policy-admin` App Role plus fresh authentication, validates a typed body, and publishes only a
  typed policy-revision request event. Core binds Mimir's policy-administration port and subscribes
  to `operator.policy-revision.requests` only under the same selection. Mimir validates schema,
  restricted Rego, and Release maximums through injected read-side ports, verifies the signed
  Operator request receipt, signs through a non-exportable Azure Key Vault key adapter, and stores
  immutable revisions plus the activation pointer through the installation StateStore seam. The
  stored revision includes the versioned Key Vault key id, the exact signed-message format, the
  signing algorithm, and the raw signature. Mimir verifies the signature before activation, and Core
  re-verifies active revisions before admission-policy or approval-profile consumption; missing,
  tampered, or wrong-key signatures fail closed. Rego validation uses a release-pinned OPA
  capabilities allowlist aligned to the Core image's OPA 1.18.2 and with network access disabled.
  Admission revisions without policy tests are refused until Release-shipped policy tests arrive
  with #1822.
- Production Release capability maximums still arrive with #1822. Until that source is configured,
  Mimir fails closed for any requested ActionType mode above `shadow`. The first implementation uses
  the existing tracked-state StateStore persistence convention rather than dedicated
  `policy_revision` and `policy_activation` PostgreSQL tables; a later storage migration can split
  those logical records into physical tables without changing the Mimir write contract.
- Policy activation pinning and governance quorum for relaxing multi-operator revisions are
  implemented through the typed Mimir -> Var -> Mimir event path. Mimir records every accepted
  revision immutably before activation, applies single-operator production revisions immediately,
  applies provably tightening multi-operator admission revisions immediately, and routes every
  other multi-operator revision to Var on `object.policy-activation-request` for governance quorum
  before moving the pointer. Anything
  other than the same Rego with an unchanged ActionType set and non-raising mode changes is treated
  as relaxing. Core binds the active admission pointer at decision start, evaluates the pinned Rego
  under the release-pinned OPA capabilities file when OPA is available, and stores the pinned
  policy digest on T0, T1, T2, and operator-request HIL parks so replay and resume keep the
  original decision input. When no active admission pointer exists, the operator policy input is
  `None` and existing decision behavior is unchanged. OPA or policy-read failures fail closed to
  human approval instead of allowing action, and cancelled OPA evaluations kill their subprocess.
  Full-authority development category-denial resume intentionally re-reads the current pointer as a
  fail-closed revalidation; a changed result keeps the park held instead of raising authority.
- The Operator service and Core both read the selected product profile from the canonical product
  profile JSON configuration. The Terraform root passes the same `product_profile_json` value to
  both workloads. Core-only convenience inputs such as `FDAI_PRODUCT_ADDONS_JSON`,
  `FDAI_PRODUCT_PROFILE`, or a Core config file must be materialized into that canonical JSON before
  Operator starts. Missing profile JSON keeps `policy-administration` unselected, and malformed
  profile JSON fails startup validation.
- Deploying the add-on also requires infrastructure for Mimir's signing dependency: a
  non-exportable Key Vault policy key, the Key Vault Crypto User role grant for the dedicated
  workload identity, and `FDAI_POLICY_ADMIN_KEY_VAULT_KEY_ID` plus
  `FDAI_POLICY_ADMIN_KEY_VAULT_MI_CLIENT_ID` in Core. Until Terraform provisions those inputs, the
  root `product_profile_json` validation refuses `policy-administration` even though local and test
  composition can exercise the add-on with fake infrastructure.
- The Entra bootstrap now defines the `policy-admin` App Role and requests the `auth_time` optional
  claim for Operator API access tokens. Live tenant assignment and consent remain deployment
  operations outside this repository.
- The policy route signs a new Operator request receipt version, `1.2.0`, for policy revision
  requests. Existing `1.0.0` and `1.1.0` receipt digests remain byte-compatible for other Operator
  requests.
- The single-operator production profile reduces separation of duties by design. Customers that
  need it keep the multi-operator profile.

The dialogue-state request field and snapshot table are neither a governance profile nor an approval input: they carry no principal authority, grant, or profile selection, and a profile never reads them to decide.

## Related docs

| To learn about | Read |
|----------------|------|
| Decision record | [ADR-0003](../architecture/decisions/0003-hub-managed-lifecycle-and-operator-governance.md) |
| Risk classes and the development profile | [Risk Classification](risk-classification.md) |
| Standing authorization contract | [Escalation and Standing Authority](escalation-and-standing-authority.md) |
| Promotion and approval integrity | [Security and Identity](../architecture/security-and-identity.md) |
| Operator API request boundary | [Console Operations](../interfaces/console-operations.md) |
| Authorization policy evaluation | [Execution Authorization Ontology](execution-authorization-ontology.md) |
| Delivery status and remaining work | [Implementation ledger](../../roadmap-implementation/decisioning/operator-governance-profiles.md) |
