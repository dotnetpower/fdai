---
title: Subscription Genesis Assurance
---
# Subscription Genesis Assurance

> **Deployment distribution:** The [constitution](../architecture/fdai-constitution.md#article-1-purpose-and-scope) defines three installation paths: the one-command source deployment, the signed offline package, and the [Hub-managed lifecycle](hub-managed-lifecycle.md), which is designed but not yet implemented. Any installation gate in this document that the constitution does not list is superseded and no longer applies.

This document defines falsifiable safety, completeness, recovery, and operator-experience gates
for the [Subscription Genesis Provisioning](subscription-genesis-provisioning.md) lifecycle.

> **Scope:** These controls apply to empty and partially configured Azure subscriptions. They do
> not authorize a live deployment, model call, quota request, or resource mutation.
>
> **Implementation ledger:** Delivery evidence is tracked in the
> [Subscription Genesis Assurance implementation ledger](../../roadmap-implementation/deployment/subscription-genesis-assurance.md).

## Design at a glance

Each finite manifest uses one subscription/environment lock, sealed plans, and independent postconditions.
Any unproved requirement ends as `blocked`, `failed`, `cancelled`, or `incomplete`, never `ready`.

## Foundation and external control planes

Foundation uses a bounded local control-plane exception before the first Azure execution host exists:

- **Local boundary:** The signed-in human creates groups, private state, networking, identity, and
  host; no Key Vault, PostgreSQL, model, or application data-plane writes.
- **State cache:** Use `umask 077`, mode-`0700` directories, mode-`0600` regular files, no links or
  secret inputs, and bounded lifetime. Owner-only permission bits remain exact. A setgid bit added
  by a Kubernetes `fsGroup` is acceptable only when group and other permission bits remain zero.
  Record the digest; never upload state as evidence.
- **Stable names:** Derive globally unique names once, publish only digests, and reuse on resume.
  Never choose another state account after a partial Foundation attempt.
- **Remote authority:** Migrate Terraform state, matching lineage, serial, addresses, IDs, and
  managed count; never infer it. Require zero-change remote plan and versioning readback before cache deletion.
- **Data protection:** Require Blob versioning, soft delete, TLS, key-auth/public-access disablement,
  private endpoints/DNS, and leases as postconditions; best-effort enablement cannot close Foundation.

External control planes are first-class dependencies:

| Dependency | Required assurance |
|------------|--------------------|
| Azure | Exact cloud, tenant, subscription, provider registrations, policy assignments, locks, quotas, terms, and effective RBAC are captured at plan time and rechecked before each mutation. |
| Source host | Repository, immutable commit, signed bundle, dependency lock, and managed-host bootstrap inputs match the run manifest. |
| Workflow host | Repository authorization, protected environments, approvers, runner labels, concurrency group, and retention policy are verified without granting FDAI runtime authority. |
| Identity directory | App registrations, App Roles, groups, redirect origins, owners, admin consent, and tenant match are planned and read back. |
| Artifact sources | Online allowlists or the verified offline kit cover every wheel, binary, provider, image, signature, and software bill of materials entry. |

### VM hardware discovery

Connected preparation reads the full regional catalog using the signed
[hardware policy](../../../infra/genesis-runner-image/vm-sku-policy.json). Preferences rank
compatible x64/Gen2 managed-host hardware; unlisted compatible SKUs remain selectable. It also
resolves one exact Canonical Ubuntu 24.04 Marketplace version. Policy reads hold a bounded
no-follow descriptor, reject unsafe ownership, links, and write modes, and detect in-read changes.
Unavailable CLI contexts fail before provider reads without exposing private paths.

| Role | CPU and memory | OS disk |
|------|----------------|---------|
| Foundation host | Sustained 8 vCPU, 16-32 GiB | Ephemeral Local ResourceDisk large enough for the exact Marketplace image |

ARM, GPU, confidential, constrained-core, and incompatible storage variants aren't substitutes.
Catalog reads stay within one exact subscription/region, four pages, 4096 rows, 8 MiB, and 90
seconds; continuation cannot reset those bounds or repeat a page. Each request and the separate
quota read have 30-second limits. Complete metadata, Location/Zone restrictions, and the host's
regional/family quota all gate preparation. Missing family usage is unknown, never an assumed
zero-quota fallback.
Private replay distinguishes restricted, incompatible, incomplete, and quota outcomes; missing
hardware leaves candidate counts unknown, never assumed zero. Failed reads retain completed snapshots, their failed stage, and unknown unobserved digests.

Preparation fixes the host, exact Marketplace version, and checksum-pinned bootstrap toolchain.
Apply rechecks the sealed host, Marketplace image metadata, quota, expiry, and approval. After host and human-identity reads,
Foundation revalidates the exact plan and expiry before its claim. Existing claims, including partial effects without receipts, only verify
effects: no reselection, resize, region switch, or repeat apply. Complete standalone kit builds
require a fresh output directory and never erase a prior release. No capacity or price is guaranteed; recovery and deployment verification remain
separate. Checkout changes require a new signed kit before operational use. Interrupted signing leaves no reusable signature; incomplete metadata must fail independent verification.

Artifact-offline deployment can select a separately verified prebuilt host image when bootstrap
artifacts cannot be downloaded. Only that optional path evaluates builder and verifier capacity,
managed-image provenance, and image-specific approval or recovery.

### Host and Foundation execution

Enrollment requires provider-hosted authorization and protected input, or pauses for an approved
existing host. Registration/remove/GitHub tokens and database passwords never enter Terraform input/state,
process arguments, Azure Run Command payloads, logs, or chat.

The local router requires complete absolute artifact, trust, profile, variable, and access paths
for Foundation plan/apply, Bastion enrollment, attestation, and state handoff.
Each new effect needs mode-`0600` approval bound to run, source, stage, exact evidence digests, and
at most 24 UTC hours. Single-human files are `dev`-only; staging/production retain protected quorum.
Another stage, changed digest, expired record, or silence grants no authority. The runner-image
plan review it approves carries the same 24-hour freshness bound, so a reviewed plan and its
approval expire together.

The runner-image `apply` command's `--auto-approve` collapses the separate approval-file-authoring
step into the apply invocation itself: it derives the approval directly from the currently
authenticated Azure operator (the same `current_actor_digest` check `--approval-file` approvals
already require, so a service-principal or non-human session is still refused) instead of reading a
pre-authored file. It accepts exactly one of `--approve` with `--approval-file`, `--auto-approve`,
or `--resume-verification`; it is reachable only under the same dev manual single-approver profile
every runner-image apply already requires, and every other check (profile match, plan and Terraform
digests, source revision, provider drift, claim idempotency) stays unchanged.

Run Command bundle staging applies the same boundary before transport. Its private approval binds
the exact provision profile and complete target descriptor. The coordinator recomputes the
tenant/subscription binding from the active Azure account, verifies the current human actor, and
reads back the selected VM resource id, private address, and deployment UAMI before writing the
pre-effect claim. The staging approval does not authorize a later Terraform or workload apply.

Connected Foundation boots the managed host from the exact Marketplace version and supplies the
checksum-pinned bootstrap script as reviewed VM custom data. The script installs exact tool
versions, writes the attestation manifest, removes credential residue, and exposes only the
attestation and state-migration helpers needed by later stages. Foundation readback verifies the
host, identity, toolchain, network, and zero-change plan before publishing a receipt.

Every effect writes an immutable claim first. A claim or receipt permits only verification on restart,
not repeated apply, enrollment, transfer, or migration. Enrollment receipts bind the exact human claim
and need fresh Bastion identity, toolchain, service, and GitHub runner readback. Registration material
uses only SSH stdin over the exact Bastion tunnel, never Terraform, arguments, Run Command, or records.
The optional artifact-offline image path retains its existing verification-only recovery contract.
A new connected Foundation run does not require, adopt, or wait for an image-build receipt.
This registration-token prohibition remains unchanged when Run Command is selected later for bundle
staging. That transport accepts only fixed non-secret target, private-relay, size, count, mode, and
digest coordinates and executes a repository-owned bootstrap plus digest-bound receiver. An immutable
claim precedes relay listening and invocation. The relay pins the target host's private source address,
and WSL pins the independently supplied ephemeral certificate digest before payload transfer. One
verification-only recovery claim, typed host results, fixed host cleanup, and relay shutdown are
required before the staging receipt can close. No cloud staging artifact is created, and staging
never carries approval or Terraform execution authority.
Portable status carries digests, counts, stage state, and safe booleans; IDs, SSH/state paths, and raw
plans stay private. State-handoff claims bind the authenticated human's target-scoped digest; backend
authority and terminal receipts bind that claim. Remote cleanup records exact intent, deletes the
archive/raw worktree, verifies absence, then writes evidence. Any raw residue blocks completion.

Every bounded child command runs in a separate process group. A presentation-only dot goes to
stderr every 10 seconds while the command is still running, and timeout cleanup terminates the
complete group before the router records failure. Captured stdout and diagnostics aren't rewritten
or copied into portable status. The local sequence stops after verified Foundation state handoff;
protected application planning and complete readiness remain separate evidence gates. Direct Foundation command and cleanup failures never format private argv or filesystem paths; cleanup precedes success and preserves an original failure. Nested main-thread Genesis execution forwards termination and completes child cleanup before its parent's grace expires. Foundation initially uses Terraform's local backend; only the digest-bound migration archive activates the fixed signed AzureRM backend example for the attested host. Verification-only resume compares every immutable execution file, including signed empty placeholders, against a fresh authenticated bundle, allowing only the exact nonempty private state and backup paths as recovery data, never additional source or apply authority.

Only independent siblings with separate outputs may run concurrently; workers never write portable
status. The parent joins and deterministically orders results for one transition, waiting for or
terminating every sibling before recording failure. Provider registrations remain retained mutations;
policy probes keep serial ownership-checked cleanup. Parallel branches cannot approve, claim success,
advance Terraform state, or authorize dependent stages.

Manifest-compiled repository settings apply idempotently and report missing variable/secret-reference
names, never values. Generate database credentials on the private host, store them in the approved
secret provider, and consume by reference; resume never implicitly rotates them.

## Planning, authority, and concurrency

- **Finite dependency graph:** Every manifest entry declares prerequisites, owner, executor,
  approval class, idempotency key, timeout, no-progress timeout, rollback, postcondition observer,
  and evidence schema version. Cycles and unknown dependencies block planning.
- **Single active run:** A lease keyed by cloud, tenant, subscription, environment, and Terraform
  root prevents concurrent genesis or teardown. Lease loss stops new work and requires operator
  review before resume.
- **Time authority:** Plan expiry, approvals, leases, and evidence age use an authenticated UTC
  source with a declared skew bound. Clock uncertainty blocks mutation.
- **Approval policy:** Each mutating checkpoint requires at least one current accountable human.
  High-impact foundation, identity, network, production, or teardown plans use the configured
  quorum. Approvers and execution identities remain distinct.
- **Dry run and rollback:** A successful plan and rollback rehearsal are required before apply.
  Destructive migration or adoption needs a verified backup/restore point and a separately approved
  rollback plan.
- **Cancellation:** Cancellation stops scheduling new entries, lets an in-flight provider call
  reach its bounded terminal receipt, releases leases, runs only preapproved cleanup, and ends
  `cancelled` or `incomplete`.
- **Apply ambiguity:** An absent claim can replan. A claim without a receipt can resume verification
  only. A failed or ambiguous claim cannot retry automatically.

Existing resources are adopted only from an explicit address allowlist and exact immutable
property match. Management locks, deny assignments, policy remediations, or foreign ownership make
the entry a conflict. The run never removes a lock or policy assignment unless that exact mutation
is independently designed and approved.

Before approval, the plan reports the projected monthly cost, one-time model validation budget,
quota consumption, public IP count, egress profile, backup retention, and resources that do not
scale to zero. A profile cost ceiling blocks plans above the approved amount.
Connected deployment has no retained builder, verifier, Firewall, public IP, disk, or image-build
graph. Artifact-offline deployments that explicitly select the optional prebuilt-image path include
that path's retained resources in their own cost review.

## Network and execution-host assurance

Exact-subscription discovery checks ops/app VNet and peering spaces, VPN and gateway ranges,
hub/route-table prefixes, local host routes, Private DNS Resolver ranges, and endpoint subnets.
Unobservable external ranges require operator constraints, not assumed safety. For resource-group-
scoped CLI types, list bounded subscription-wide IDs, then read each exact ID concurrently.

Default forwarding (`default` or route-only `0.0.0.0/0`) reserves no address space. Exclude it only
from routes; declared VNet, peer, gateway ranges and non-default routes remain constraints.
Missing/malformed evidence blocks selection. A peering in the `Disconnected` state, which a deleted remote network leaves behind in another team's VNet, is not missing evidence: its remote range stays reserved, so unrelated leftovers never stop an installation. An unrecognized peering state still blocks. Fewer than two candidates reports only available and
required counts with a review action. Selection never edits routes/firewalls or proves reachability.
The reviewed pool ends with `172.26.0.0/24`, which is chosen only when every earlier range is occupied
and obeys the same overlap rules. The pool never lists `172.30.0.0/16` or `172.31.0.0/16`, because Azure
Container Apps and AKS reserve them. An explicit range inside them is refused before anything is created.

Standalone uses the verified bundle, not the checkout. Its exact policy/module file set rejects changed, missing, or extra bytes. Fixes need a rebuilt signed kit;
editing extracted sources or disabling verification is unsupported.

The profile verifies operator-through-VPN and runner-to-service paths; VPN grants no deployment
authority. It must prove:

- DNS, TCP, TLS, identity, management-plane, GitHub or manual transport, artifact, state, Key Vault,
  PostgreSQL, Event Hubs, registry, model, and monitoring paths from the actual host;
- effective target-cloud routes, firewalls, NSGs, service tags, proxy trust, and private DNS;
- checksum-pinned tools and images, with no unverified `latest` download during a protected run;
- authenticated bundle sources via fixed trusted interpreters; no execute-bit or PATH fallback;
- distinct authenticated archive and extracted-executable digests where packaging changes bytes,
  with one schema-versioned toolchain digest shared by planning, image tags, and attestation;
- bounded egress or a complete signed offline kit; and
- a healthy runner heartbeat after reboot or deallocation behavior appropriate to its disk model.

Sovereign-cloud suffixes, audiences, service tags, and services must match; no public fallback.

## Database and semantic assurance

The database bootstrap manifest separates infrastructure, schema, data, and runtime authority:

| Gate | Required evidence |
|------|-------------------|
| Server | Version, region, zone posture, storage, backup, retention, encryption, private DNS, TLS, parameters, locale, and time zone match the profile. |
| Recovery | A fresh backup or restore point exists before destructive work; restore is rehearsed for the selected production class and bound to an RPO/RTO. |
| Migration | Legacy and service-owned heads, dependency order, transaction behavior, locks, statement deadlines, adoption records, and rollback references are exact. |
| Roles | Migration, owner, runtime, read, Job, and executor principals have only declared grants; runtime identities cannot run DDL or assume migration authority. |
| Extensions | Every required extension and version is present before dependent schema or catalog work starts. |
| Semantic release | The signed bundle enumerates the deployable ontology, rule, workflow, ResourceType, prompt, and product-default set with exact versions and digests. |
| Projection | Immutable read projections match the release digest and preserve deployment-owned settings through compare-and-set rules. |

"Every repository catalog entry" does not mean every collected reference is enabled. The manifest
classifies entries as `runtime-required`, `reference-only`, `optional-disabled`, or
`deployment-overlay`. Only reviewed runtime-required entries become active defaults, and all action
modes remain shadow-only.

Service activation waits for one atomic readiness marker binding every migration head, semantic
release digest, default-set digest, role manifest, and timestamp. Runtime-principal readback must
match that marker. A migration principal cannot certify its own runtime access.

## Model assurance

Model planning accounts for capability reuse and aggregate quota. Multiple capabilities can share a
deployment only when the registry explicitly permits the same publisher, family, version, SKU,
content-filter policy, data zone, and workload isolation class. Otherwise they receive separate
capacity.

The capacity plan includes input and output tokens, cached-token treatment, requests per minute,
concurrency, provider SKU units, per-model quota, regional quota, current deployments, reserve,
retry behavior, and expected burst. Quota is reserved with a compare-before-apply check immediately
before creation; drift forces replan.

The plan also verifies:

- account ownership and private endpoint/DNS closure;
- publisher terms, subscription eligibility, content filtering, responsible-AI policy, data
  residency, and preview restrictions;
- deployer, runtime, and Operator roles without local keys;
- exact endpoint-to-deployment bindings and no borrowed account;
- quantitative success, throttling, throughput, latency, and cost thresholds; and
- an explicit live-model approval because probes incur cost and send test content.

A quota increase is an external human-reviewed prerequisite. `fdaictl` can produce the required
capacity evidence and status, but it does not assume approval, poll forever, or create a smaller
deployment silently. Partial model creation is cleaned up only by a sealed cleanup plan.

## Inventory completeness and progress assurance

Genesis scans one exact subscription root. It accounts for top-level resources, mapped types,
unmapped provider types, extension resources, and separately bounded child-resource sources such as
ARM and Kubernetes. A source limit does not turn into successful truncation: the run emits a
stable blocker with the observed limit and required next action.

Truncated properties cannot certify a complete generation. Only the final verified relationship
set enters snapshot staging; rejected candidates retain incomplete relationship coverage without
freezing verified objects. Graph commit and Resource-event delivery have separate durable completion
markers, so initial readiness cannot substitute one for the other.

Reviewed state enrichers run after complete collection and before promotion. Each exact child read
uses the same signed target, response, concurrency, and deadline bounds, and it can add only typed
provider evidence. The enrichment chain pins one active base generation; a changed pin blocks
promotion instead of combining retained state from different generations.

The count phase and collection phase are not transactionally consistent because Azure resources can
change. Progress therefore presents the denominator as an estimate and completeness from the final
provider coverage receipt. Deletes or creates during collection either reconcile in the same
complete generation or leave a newer-change overlay that blocks genesis closure.

The current coordinator retains one bounded generation for relationship validation while staging
objects in PostgreSQL. The [operational graph's capacity contract](../architecture/continuous-operational-instance-graph.md#bounded-persistence)
and signed collection policy constrain collection; this is not a disk-backed unlimited stream.
If the full subscription cannot fit those bounds, planning requires a reviewed partition strategy
before scanning and never silently narrows the declared scope.
Resource staging atomically retains bounded immutable chunks; production context also binds effective policy, management target/audience, request rate, vocabulary mappings, and signed fallback content to its
checkpoints. ARG additionally pins generated queries, reviewed relationships, and transport settings; installed FDAI producer source, including ARM overlays, is content-bound. Fully collected and enriched candidates are sealed and can resume without provider reads only in the same context, with original clocks, complete evidence, and active-base revalidation.
Resource-only replay cannot certify completion: unfinished provider streams still need independent continuation validity, relationship evidence, and final scope coverage. Sealed-candidate recovery is not partitioned ontology publication or a Genesis readiness receipt. Source cleanup retains a separate deadline of at most five seconds, shortened by the configured progress budget, after cancellation or run expiry; failed cleanup cannot mask cancellation or authorize promotion after a final fence.

The inventory identity receives only read roles on the declared subscription and write access to
its private staging and event surfaces. RBAC propagation is explicitly observed before collection.
Private AKS or another child source is included only after endpoint, certificate, audience,
workload identity, and provider authorization checks pass; otherwise its declared scope remains
incomplete.

Progress separates completion from time:

- exact stage and checkpoint counts report completed work;
- resource and page denominators remain labeled estimates;
- fixed weights provide only completion fraction, never elapsed-time prediction;
- estimated completion time appears only with a minimum sample window and stable rate, and
  disappears on retry, throttling, approval wait, or denominator change;
- every event has schema version, run id, attempt id, monotonic sequence, previous-event digest,
  current counters, sanitized reason, and resume cursor reference; and
- the CLI, workflow summary, Operator API, and Console localize labels, support screen readers, and
  bound retained events and rendered text.

The postcondition observer is distinct from the inventory writer identity. It reads the active
generation, coverage manifest, freshness, and graph counts after promotion. Only that readback can
close the initial scan.

## Operational closure and test matrix

Readiness additionally requires event-bus round-trip, DLQ reachability, canary audit no-op, runtime
health, guarded-processing readiness, model binding, database read, catalog digest, inventory
freshness, monitoring, budget alert, and operator notification checks.

The run publishes bounded notifications on approval wait, no-progress warning, failure,
cancellation, cleanup failure, and readiness. Notifications contain run and stage references only.
Logs and evidence have byte, item, and retention limits and exclude secrets, target identifiers,
provider payloads, prompts, and model output.

The end-to-end matrix includes:

- empty, manually bootstrapped, older FDAI, and foreign-resource subscriptions;
- public Azure, private Azure with VPN, existing host, managed VM, and signed offline kit;
- developer and production profiles, including quorum and backup requirements;
- policy deny, management lock, address overlap, DNS failure, route failure, RBAC delay, quota race,
  provider throttling, model-term failure, migration failure, catalog mismatch, inventory
  truncation, process crash, lease loss, cancellation, cleanup failure, and clock skew;
- interruption before and after every external effect, claim write, receipt write, and state
  migration boundary; and
- second-run no-change, upgrade from a supported older manifest, rollback, restore, teardown, and
  environment cleanup.

Live validation uses a dedicated approved subscription, exact pushed revision, green required CI,
cost ceiling, expiry, and teardown plan. It never reuses a customer environment as a test fixture.

## Pre-login hardening evidence

The recorded pre-login campaign covers H01-H109. The focused local gates leave no finding above Low;
subscription-backed receipts remain post-login work.

| Round | Finding and resolution | Focused evidence |
|-------|------------------------|------------------|
| H01 | Terraform failure output could disclose state-derived values. The CLI now maps it to bounded stable reason codes. | `test_terraform_failure_is_redacted_to_stable_reason` |
| H02 | Journal reads checked a path before reopening it and could follow a replacement link. Reads now use one no-follow descriptor and validate that descriptor. | `test_journal_reader_never_follows_symlink` |
| H03 | Profile reads had the same check-then-open race. They now read through one no-follow descriptor with mode and size validation. | `test_profile_reader_never_follows_symlink` |
| H04 | Resume input could claim both a terminal receipt and failure. The reducer now rejects that contradictory state instead of selecting a recovery action. | `test_resume_rejects_failed_state_after_terminal_receipt` |
| H05 | A journal did not bind its manifest, so a changed source revision could resume old progress. Every event now binds one immutable context digest. | `test_simulation_refuses_resume_under_changed_manifest` |
| H06 | Stage idempotency keys bound the profile but not the source revision. They now include both, preventing cross-revision effect reuse. | `test_idempotency_keys_change_with_source_revision` |
| H07 | Model capacity accepted booleans and non-finite ratios, which could bypass validation or fail during arithmetic. Boundary validation now rejects them. | `test_capacity_rejects_non_numeric_and_non_finite_inputs` |
| H08 | License parsing accepted permissive base64 forms and duplicate capabilities. It now requires canonical base64url and a unique sorted capability set. | `test_license_rejects_noncanonical_base64_and_duplicate_capabilities` |
| H09 | Offline kit hashing trusted path metadata collected before opening the file. It now verifies descriptor identity and detects mutation during hashing. | `test_offline_hash_rejects_replaced_file_identity` |
| H10 | Bundle hashing had the same replacement race and no aggregate size bounds. It now checks descriptor identity during hashing and enforces file, count, and total ceilings. | `test_bundle_hash_rejects_replaced_file_identity` |
| H11 | Local inspection treated installed tools as readiness even when Azure had no active account. It now performs a read-only, identifier-free authentication check and fails closed. | `test_azure_authentication_fails_closed_without_login` |
| H12 | The offline kit staged only the `fdaictl` wheel and omitted its transitive runtime wheels. Release staging now exports hashed production dependencies and downloads binary wheels into the signed kit. | `test_release_scripts_use_the_installable_distribution` |
| H13 | Bundle verification authenticated content but ignored its declared CLI compatibility window. It now blocks versions outside the signed minimum and maximum. | `test_bundle_rejects_incompatible_cli_version` |
| H14 | Profiles did not bind the intended tenant and subscription, allowing reuse against another active login. They now require a deployment-local target digest. | `test_profile_init_requires_digest_bound_target` |
| H15 | Rehearsal marked completed stages as `verifying`, making interruption status dishonest. The journal now has an explicit `completed` state and resumes only those stages. | `test_simulation_interrupts_and_resumes_without_duplicate_stage` |
| H16 | The journal accepted `ready` as a first event and allowed work after terminal failure. Transition checks now require completed readiness evidence and close terminal runs. | `test_journal_rejects_ready_without_readiness_evidence` |
| H17 | Offline planning reopened and reparsed the manifest after verification, allowing a replacement race. It now consumes only paths returned by the verified result. | `test_offline_kit_verifies_signature_exact_files_and_compatibility` |
| H18 | The compiled manifest sealed broad stages but not the concrete minimum platform and service inventory. It now enumerates provider registration, foundation, data, model, five-service, Job, Console, and monitoring entries. | `test_compiler_emits_finite_ordered_manifest` |
| H19 | A ready rehearsal returned before validating the requested run and manifest. Ready journals now pass the same context checks as interrupted journals. | `test_ready_simulation_still_validates_run_and_manifest` |
| H20 | Bundle verification could block while opening a FIFO before type validation. It now rejects every non-regular payload before opening it. | `test_bundle_hash_rejects_fifo_before_open` |
| H21 | Profile inspection recorded a target digest but did not compare it with the active Azure context. It now derives the active binding without disclosure and requires an exact match. | `test_active_target_binding_is_stable_and_identifier_free` |
| H22 | Offline planning let callers choose the CLI version and platform used for compatibility checks. It now binds the installed version and runtime-derived platform. | `test_runtime_platform_is_not_caller_controlled` |
| H23 | Bundle verification trusted an arbitrary `sbom_path` and did not prove component coverage. It now requires a declared CycloneDX 1.5 SBOM whose SHA-256 entries exactly cover the payload. | `test_bundle_rejects_incomplete_sbom` |
| H24 | Offline planning accepted an arbitrary infrastructure directory unrelated to the signed kit. It now safely extracts and verifies the kit-declared deployment bundle and plans only its `infra` root. | `test_bundle_archive_rejects_path_traversal` |
| H25 | Verified Terraform, provider, and bundle paths could be replaced before execution. Planning now copies them to a private tree while rechecking signed digests, then executes only that snapshot. | `test_materialization_rejects_artifact_replaced_after_verification` |
| H26 | Release staging could label host binaries and wheels as another target platform. It now rejects cross-platform staging until target-specific artifact resolution exists. | `test_release_scripts_use_the_installable_distribution` |
| H27 | Idempotency keys used only a 12-character revision prefix, allowing rare cross-revision collisions. They now bind the complete source commit. | `test_idempotency_keys_change_with_source_revision` |
| H28 | Planning followed an existing work-directory link and could truncate a linked CLI configuration. It now requires a new private directory and creates configuration with no-follow exclusivity. | `test_plan_work_directory_and_config_reject_existing_links` |
| H29 | A kit could declare one bundle version while carrying another valid signed bundle. Planning now requires both signed version claims to match. | `test_plan_rejects_bundle_version_mismatch` |
| H30 | ARM64 hosts inherited x86 staging defaults and failed despite being supported. Staging and the drill now derive defaults from the host while still rejecting explicit cross-platform requests. | `test_release_scripts_use_the_installable_distribution` |
| H31 | Local inspection could report `ready` without execution-host, transport, workload-identity, or offline-kit evidence. It now returns `review` until that external evidence is verified. | `test_local_inspection_cannot_claim_execution_host_readiness` |
| H32 | License inspection could report signed but runtime-invalid identifiers or unverified image and tenant bindings as active. It now enforces canonical identity and caller-bound digest checks. | `test_license_rejects_invalid_identifiers_and_unverified_bindings` |
| H33 | The air-gap drill executed checkout source instead of the wheel it shipped. It now installs only from signed kit wheels with `--no-index` inside the isolated network namespace and runs that `fdaictl`. | `test_release_scripts_use_the_installable_distribution` |
| H34 | Dependency download used the `uvx` interpreter ABI instead of the CLI build interpreter. It now pins wheel resolution to the exact Python used to build and verify the kit. | `test_release_scripts_use_the_installable_distribution` |
| H35 | Journal replay verified hashes but skipped legal transition checks, allowing a crafted first `ready`. Replay now applies the same transition reducer as append. | `test_journal_replay_rejects_ready_without_readiness_evidence` |
| H36 | A blocked run was nonterminal and could continue without a new reviewed run. `blocked` now closes the journal like other fail-closed terminal states. | `test_journal_rejects_event_after_blocked_state` |
| H37 | Boolean utilization and reserve ratios still passed finite-number checks. Capacity validation now rejects booleans for both ratio fields explicitly. | `test_capacity_rejects_non_numeric_and_non_finite_inputs` |
| H38 | The root productization pytest process could not import the independent CLI project. Productization now runs CLI tests in that project's environment before the root suite. | `test_productization_builds_the_installable_deployment_cli` |
| H39 | A two-event journal could mark only `system-readiness` complete and then become ready. Ready now requires every compiled manifest entry completed in exact order. | `test_journal_rejects_ready_with_only_readiness_stage` |
| H40 | Terraform inherited ambient control variables such as `TF_CLI_ARGS_plan=-destroy`. Planning now rejects Terraform controls and constructs a minimal allowlisted environment with a private data directory. | `test_terraform_environment_rejects_ambient_plan_controls` |
| H41 | Relative work paths were reinterpreted beneath Terraform's later working directory. Planning now converts them to absolute paths without resolving a hostile link. | `test_relative_plan_work_directory_becomes_absolute` |
| H42 | Offline-kit verification accepted an arbitrary signed SBOM payload. It now requires CycloneDX 1.5 with unique SHA-256 components that exactly cover every other kit file. | `test_offline_kit_rejects_incomplete_sbom` |
| H43 | Inspection required GitHub CLI even for manual transport profiles. Tool prerequisites now follow the selected transport. | `test_manual_profile_does_not_require_github_cli` |
| H44 | Non-force profile initialization used a replacing rename after its existence check, so concurrent creation could be overwritten. Publication now uses atomic no-replace linking. | `test_profile_publish_never_replaces_concurrent_destination` |
| H45 | The air-gap drill installed and executed the kit before authenticating it. A trusted external verifier now checks the signed manifest and wheel digests before installation. | `test_release_scripts_use_the_installable_distribution` |
| H46 | Kit compatibility recorded architecture but not Python ABI or libc. The signed manifest now binds the runtime implementation, minor version, and libc identity. | `test_offline_kit_verifies_signature_exact_files_and_compatibility` |
| H47 | Malformed bundle archives escaped the CLI's stable error boundary as `TarError`. Extraction now maps archive parser failures to a bounded bundle verification error. | `test_bundle_archive_maps_malformed_input_to_stable_error` |
| H48 | A truncated gzip raised `EOFError` outside the normalized archive error path. It now produces the same bounded verification failure. | `test_bundle_archive_maps_truncated_gzip_to_stable_error` |
| H49 | The drill installed wheels from mutable kit storage after verification. The external verifier now materializes every wheel into a private digest-checked snapshot used by `pip`. | `test_materialization_snapshots_every_python_wheel` |
| H50 | The drill extracted the bundle before authenticating the kit, exposing unbounded archive parsing. It now materializes, safely extracts, and verifies the signed bundle only after external kit verification. | `test_release_scripts_use_the_installable_distribution` |
| H51 | Manual drill steps still executed Terraform and providers from mutable kit paths. Every Terraform path now points to the authenticated private snapshot. | `test_release_scripts_use_the_installable_distribution` |
| H52 | Release staging resolved open-ended build and download tooling from the network. Hatchling and pip are now exact pins, and build, export, and download require the committed CLI lock. | `test_release_tooling_is_exactly_pinned` |
| H53 | `provision plan` had no path for Terraform's five required inputs. It now snapshots a private JSON input, rejects real or extra secrets, injects an explicit plan-only password, and removes the snapshot after planning. | `test_plan_input_is_private_canonical_and_non_secret` |
| H54 | Key-name secret detection missed sensitive webhook variables. Plan input now accepts exactly five Terraform values plus one target digest and no optional values. | `test_plan_input_rejects_real_password_and_extra_secret` |
| H55 | Offline plans were not bound to the inspected tenant and subscription intent. Planning now requires the reviewed profile, matches its target digest to plan input, and rechecks an active Azure account when available. | `test_plan_input_must_match_profile_target_binding` |
| H56 | Optional model demand was included in blocking required TPM, causing valid required capacity to fail. Required and optional demand now have separate sufficiency outcomes. | `test_optional_shortfall_does_not_block_required_capacity` |
| H57 | A caller-supplied target digest did not constrain effective tenant, subscription, or region input. Planning now recomputes the digest, matches the profile region, and injects the verified subscription into Terraform. | `test_plan_input_region_must_match_profile` |
| H58 | Optional capability reserve ratios still reduced quota used for required sufficiency. Required and combined reserve are now calculated independently. | `test_optional_reserve_does_not_block_required_capacity` |
| H59 | The synthetic air-gap profile inherited a signed-in host's Azure CLI context and failed target binding. The drill now uses a private empty Azure configuration directory. | `test_release_scripts_use_the_installable_distribution` |
| H60 | The minimal Terraform environment removed both Azure CLI discovery and workload-identity settings. It now supplies a restricted trusted CLI path or target-bound non-secret Managed Identity variables. | `test_terraform_environment_accepts_target_bound_managed_identity` |
| H61 | Planning discarded the Azure CLI configuration directory used during target inspection. It now preserves only an absolute, non-linked, private directory. | `test_terraform_environment_rejects_linked_azure_config` |
| H62 | Managed Identity plans were rejected by an unrelated ambient Azure CLI account. CLI target matching now applies only to CLI authentication; MSI is validated through its target-bound variables. | `test_managed_identity_plan_ignores_unrelated_cli_account` |
| H63 | A duplicate CLI target check still negated the Managed Identity exception. The duplicate was removed and the complete plan handler now proves it reaches signed-kit verification under MSI. | `test_complete_plan_handler_reaches_verification_under_msi` |
| H64 | An optional-only model deployment group called `max()` on no required reserve values and crashed planning. Such groups now use zero required reserve and remain review-only. | `test_optional_only_deployment_group_is_review_only` |
| H65 | The air-gap drill accepted one generic plan failure that could occur before provider authentication. The CLI now emits a distinct redacted authentication marker, and the drill requires it. | `test_terraform_failure_is_redacted_to_stable_reason` |
| H66 | The drill required provider-authentication evidence but did not require Azure CLI and disabled MSI. Azure CLI is now an explicit prerequisite. | `test_release_scripts_use_the_installable_distribution` |
| H67 | `--skip-stage` left the prior empty Azure profile directory and failed on recreation. Reset now removes every generated verification directory before rebuilding it privately. | `test_release_scripts_use_the_installable_distribution` |
| H68 | Source instructions invoked an ambient stale `fdaictl` and claimed no entry point existed. They now select the independent project and link the current implementation ledger. | documentation command and link checks |
| H69 | Release staging signed ambient Terraform and OPA executables from `PATH`. It now downloads pinned versions and verifies platform-specific official SHA-256 values before use. | `test_release_tooling_is_exactly_pinned` |
| H70 | The Python compatibility tag omitted the actual ABI and could equate free-threaded and standard builds. It now binds the interpreter's full `SOABI`. | `test_offline_kit_verifies_signature_exact_files_and_compatibility` |
| H71 | Materialization retained digests but not verified sizes, so a replaced growing file could exhaust disk before rejection. It now enforces per-file and cumulative signed size bounds while copying. | `test_materialization_rejects_artifact_growth_after_verification` |
| H72 | The live air-gap drill stopped at license issuance because it used the retired root `src` path. It now resolves the independently packaged Core and service-contract sources explicitly. | network-isolated `airgap-drill.sh` rerun |
| H73 | License issuance still imported a removed delivery verifier after package-path repair. It now performs Ed25519 public-key verification through the pinned cryptography dependency. | network-isolated `airgap-drill.sh` rerun |
| H74 | AzureRM planning could auto-register resource providers while reporting no mutation. The isolated plan environment now forces resource-provider registration to `none`. | `test_terraform_environment_accepts_target_bound_managed_identity` |
| H75 | The drill required ambient Terraform even though it exclusively uses the pinned kit snapshot. The stale host prerequisite was removed. | `test_release_scripts_use_the_installable_distribution` |
| H76 | Offline license inspection accepted timestamp forms and an inclusive expiry that runtime rejects. It now enforces canonical UTC `Z`, the capability-count ceiling, and exclusive `not_after`. | `test_license_rejects_noncanonical_timestamp` |
| H77 | Bundle SBOM verification silently overwrote duplicate normalized paths. It now rejects ambiguous duplicate component paths like the offline-kit verifier. | `test_bundle_rejects_duplicate_sbom_paths` |
| H78 | Plan input omitted the reviewed environment, allowing Terraform's empty default to bypass production gates. The profile environment is now injected explicitly as `env`. | `test_plan_input_injects_reviewed_environment` |
| H79 | Installed CLI checks inherited ambient `PYTHONPATH` and `PYTHONHOME`, allowing checkout code to shadow shipped wheels. The isolated drill now clears both before verification and execution. | `test_release_scripts_use_the_installable_distribution` |
| H80 | Bundle and kit hashing read until EOF even after a concurrent file exceeded its verified size. Both paths now abort immediately at the signed byte ceiling. | focused signed-artifact tests |
| H81 | License issuance truncated an existing broadly readable output before tightening permissions. It now creates a new mode-`0600` file exclusively and refuses replacement. | `test_license_output_never_replaces_existing_file` |
| H82 | The drill recursively deleted an arbitrary caller-selected work directory. Fresh runs now require a nonexistent safe absolute path, and resume requires an ownership sentinel. | `test_release_scripts_use_the_installable_distribution` |
| H83 | Resume used an empty-producing sentinel substitution and always rejected valid work directories. It now reads the private sentinel explicitly before ownership validation. | `test_release_scripts_use_the_installable_distribution` |
| H84 | Offline staging accepted an arbitrary relative or existing output root before recursive cleanup. It now requires a safe absolute path and a private staging or air-gap ownership sentinel. | `test_release_scripts_use_the_installable_distribution` |
| H85 | A known staging sentinel string was forgeable and did not prove UID ownership or private modes. A descriptor-based guard now verifies current-UID ownership, mode 0700, and a mode-0600 regular sentinel. | `test_workdir_guard_rejects_public_or_linked_roots` |
| H86 | Air-gap resume trusted the same forgeable public marker before executing retained artifacts. Fresh and resumed drills now use the descriptor-based UID and mode guard. | `test_workdir_guard_creates_and_verifies_private_sentinel` |
| H87 | Restaging an owned output preserved the prior bundle archive, which the deterministic builder refuses to overwrite. Cleanup now removes every generated single-file build output. | `test_release_scripts_use_the_installable_distribution` |
| H88 | `fdaictl doctor` reported ready from executable versions without Azure authentication. Readiness now requires a read-only active-account check and emits a stable missing-auth reason. | `test_doctor_readiness_requires_azure_authentication` |
| H89 | License inspection performed an unbounded path read before token limits, allowing FIFO blocking or memory exhaustion. It now reads a mode-0600 regular file through a bounded no-follow descriptor. | `test_license_token_reader_is_private_bounded_and_no_follow` |
| H90 | A valid manifest could declare the CLI wheel outside `python/`, so materialization omitted it. Build and verification now require the declared wheel under the snapshotted wheel directory. | `test_offline_kit_requires_wheel_under_python_directory` |
| H91 | Journal no-follow checks protected only the filename, leaving a parent-link replacement race. Journal opens now use a held current-UID mode-0700 directory descriptor. | `test_journal_never_follows_parent_directory_symlink` |
| H92 | Archive extraction expanded the complete member index before enforcing its count bound. It now streams members and stops at the limit incrementally. | bundle archive extraction tests |
| H93 | Doctor trusted cached `az account show` metadata after token expiry. It now performs a read-only ARM token acquisition with output suppressed, and inspection requires that success. | `test_azure_authentication_is_read_only_and_redacted` |
| H94 | `dispatch_apply` accepted expired plans because client-side expiry was not enforced. It now parses `expires_at` with deterministic UTC parsing and rejects expired plans fail-closed before dispatch. Status exposes `expired` without blocking read-only queries. | `test_dispatch_apply_rejects_expired_plan`, `test_status_exposes_expired_field_without_blocking_read` |
| H95 | The uniform 30-second `gh` timeout caused plan-metadata artifact downloads to fail spuriously under normal network latency. Artifact downloads now use a bounded 90-second operation-specific timeout. | `test_status_requires_one_exact_run_title` |
| H96 | No direct test proved that the client-side `request_binding_prefix` and `deployment_context_digest` formulas remain compatible with the workflow-side `validate_deploy_request.py` validator. A round-trip contract test now verifies digest and binding identity. | `test_request_binding_and_context_digest_match_workflow_validator` |

## Related docs

| To learn about | Read |
|----------------|------|
| Zero-to-ready stage order | [Subscription Genesis Provisioning](subscription-genesis-provisioning.md) |
| Host and transport profiles | [Provisioning Execution Profiles](provisioning-execution-profiles.md) |
| Required network paths | [Network Connectivity Matrix](network-connectivity-matrix.md) |
| Recovery requirements | [Control-Plane Disaster Recovery](control-plane-disaster-recovery.md) |
| Security authority | [Security and Identity](../architecture/security-and-identity.md) |
