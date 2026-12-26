---
title: One-Command Source Deployment
---

# One-Command Source Deployment

Anyone who clones the FDAI repository can deploy every FDAI resource to their own Azure
subscription with one command line after `az login`. This document defines that command, the
artifacts it may and may not create, and how it selects a 30-day Trial or a full entitlement. It
owns the first installation path in
[Constitution Article 1](../architecture/fdai-constitution.md#article-1-purpose-and-scope).

> **Status:** This is the target contract. The earlier Python source run continued from the verified
> Foundation handoff into the shared AKS or ACA application stage without a signed kit. It transfers the
> pinned source snapshot to the managed host, builds service images with the deployment registry,
> resolves Terraform providers from the public registry under committed lock files, runs
> migrations and catalogs from the checkout, and keeps the same health, inventory, and second
> zero-change checks. The
> [implementation ledger](../../roadmap-implementation/deployment/source-deployment.md)
> records the current state and the ordered remaining work.
>
> **Scope:** Runtime and provisioning topology, Trial and token semantics, and the signed offline
> package stay with the owners listed in [Related docs](#related-docs).
> Ordinary clone deployment now selects [Release Hub images](hub-image-deployment.md).
> Select `--source .` explicitly to use this document's unchanged Hub-independent build contract.

> **Current state (2026-12-26):** The Rust commands don't implement this design. `fdai-up.sh` and
> `fdaictl provision azure` run `deploy-console-azure.sh`, either with signed Release Hub images or with
> images built from the checkout. Nothing builds, verifies, or installs an offline kit, and
> `--offline-kit` is refused. To install FDAI today, use the
> [Deploy quickstart](../../user-guide/deploy-quickstart.md).

## Design at a glance

[Lifecycle Hub Bootstrap](lifecycle-hub-bootstrap.md) presents this same coordinator's exact
checkpoints through an explicit customer-side approval adapter for guided signed-image deployment.
Its browser selects only AKS or ACA. Explicit source installation remains a CLI path. The adapter
preserves actor, target, digest, expiry and destructive-change checks; terminal invocation
behavior, source independence, Trial anchoring and verification remain unchanged.

| Concern | Decision |
|---------|----------|
| Who can deploy | Anyone with a clone, an interactive `az login`, and rights to create resources and role assignments in the target subscription |
| Entry points | One line, `git clone https://github.com/dotnetpower/fdai.git && fdai/scripts/deployment/azure/fdai-up.sh --source . --region <region>`, or `fdaictl provision azure --source <checkout> --region <region>`; both run one coordinator |
| Artifact source | One clean committed checkout; service images are built from it into the deployment's own registry |
| Runtime | AKS with PostgreSQL Flexible Server or in-cluster PostgreSQL, or ACA with PostgreSQL Flexible Server |
| Release artifacts created | None: no signed kit, bundle, control package, wheelhouse, appliance, host image, SBOM, provenance, attestation, or published release |
| Keys required | None. A signing key is never an installation input |
| No integrity signing key | One durable 30-day Trial anchored to the installation's creation time |
| `secrets/integrity-signing-key.pem` | A full-catalog installation entitlement without expiry, bound to that installation |
| After the Trial | Acting work is blocked, observation continues, and every Console view shows a persistent expiry watermark |
| Approval | The invocation approves each plan it shows; deleting or replacing an existing resource needs one typed confirmation |
| Teardown | Source teardown removes only resource groups proven by retained source intent, preparation, and Foundation handoff evidence, after one typed confirmation and absence readback |
| Success | `deployment_ready=true` only after service health and a second zero-change plan |

## Design and critique

**Initial design:** Treat any private key under `secrets/` as proof of full entitlement, deploy
observation-only otherwise, and keep building a signed kit from the checkout before deployment.

**Critique:**

- A filename or an arbitrary key is not proof: an empty or mismatched file passes a presence
  check, and the offline-package signing key authenticates artifacts, not usage rights.
- The deployed runtime must never read a private key.
- Observation-only is not a Trial. A new user could never evaluate the acting capabilities.
- A Trial that only blocks acting work in the background goes unnoticed, and an expiry that a
  setting, a deleted record, or a redeployment can hide or reset is not an evaluation boundary.
- A 30-day token on the key holder's own installation degrades it unless the key holder redeploys,
  which is a Trial in everything but name.
- Building and signing a kit to deploy from source creates artifacts that nobody else verifies and
  requires a signing key that a new user does not have.

**Revised contract:** Only the upstream integrity signing key, proven by matching the tracked
integrity public key, selects full mode, and the workstation turns it into a signed installation
entitlement. The Owner chose that key on 2026-10-01, so one key now protects framework integrity
and licensing, and domain-separated documents keep a signature for one purpose from verifying for
the other. Without that key, the deployment initializes one durable Trial anchored to the
installation's creation time, and after it ends every Console view shows a persistent expiry
watermark that no setting hides. The source path builds images directly into the deployment and
creates no signed release artifact. A present but unusable key stops the run before the first Azure
effect instead of silently selecting Trial.

When the source deployment selects `read-only-console` or `enterprise-identity-governance`, it also
checks tenant-local Entra display names before Foundation preparation. FDAI binds to one shared
tenant-local `fdai-api`, `fdai-approval-bot`, and `aw-*` role-group set. Each installation derives
one Console SPA display name, `fdai-console-spa-<target-binding>`, from its complete 64-character
target binding. This keeps API roles and human role groups shared while giving each deployment
runner ownership of only its Console redirects. Duplicate exact shared or derived names stop the
source run with a fixed ambiguity reason before any Azure effect. The command does not guess among
duplicates or accept an unreviewed binding file.

**Application continuation revision:** The first implementation option was to route a completed
source Foundation into signed-kit adoption. That preserved the existing application code, but it
would have required a kit archive, provider mirror, runtime release manifest, support wheelhouse,
and Console archive. Those inputs would reintroduce the release artifact that the source path is
designed to avoid. The source path instead reuses the standalone application coordinator and swaps
only the artifact input seam:

- the managed host receives the verified source transport archive and installs the deployment CLI
  from that source snapshot;
- Terraform roots and migration support come from the snapshot, while providers resolve directly
  from public registries under the committed `.terraform.lock.hcl` files. Because no prebuilt
  wheelhouse exists, the workstation exports the committed `Cargo.lock` closure of the runtime
  packages as hashed requirements and builds the snapshot's pure-Python workspace wheels from a
  private copy, the way the kit stage does. It transfers both as one digest-bound archive. The
  host reads back its digest, installs the closure as binary-only hashed packages, installs the
  workspace wheels by hash without any index or build step, and records a receipt;
- the host acquires the kit's pinned `kubectl` and `kubelogin` releases and keeps them only when the
  committed digests match;
- service image references come from the source image stage receipt after substrate apply creates
  the deployment registry;
- the Console archive is built from the local checkout only when the Console add-on is selected;
- `--evidence-verifier-input` may carry the reviewed independent operational evidence verifier
  binding into the same application continuation; omitting it leaves source deployment values
  unchanged and the verifier off;
- every receipt records `operator-selected-source` and `release_signature_verified=false`.

After an exact Foundation recovery reaches verified state handoff, the source route enters this
same package-free application continuation. Recovery execution code may come from a newer clean
operator-selected checkout, but images, migrations, catalogs, and Console content remain pinned to
the original retained source snapshot. Before any application effect, the coordinator rechecks the
recovery apply, runner enrollment, state handoff, private handoff, target, and original run binding.
The final deployment result returns the recovery and immutable progress digests.
When enterprise identity is selected, the Entra configuration stage reads the same verified
recovery handoff for the runner principal instead of requiring the superseded original apply
handoff file.

Signed-kit adoption remains available only for recovered Foundations that explicitly continue with
an offline package.

**Ambiguous Foundation create recovery:** A source Foundation recovery may import only the exact
Bastion address when its retained review names that address as the sole pending create, the
operator explicitly selects the observed-Bastion adoption mode, Azure independently reports the
exact resource in `Succeeded`, and an existing recovery claim blocks another apply. The import
changes only the owner-only local Terraform state, records a private receipt, and still requires
the ordinary independent readback and zero-change plan. Any additional address, changed identity,
incomplete provider state, or version mismatch remains blocked.

Recovery execution uses the same operator-selected source admission as a fresh source deployment:
the current clean checkout must be the exact recovery source, but no protected branch, CI result,
published artifact, or signed release is required.
When recovered application orchestration needs newer deployment code, the workstation transfers a
digest-verified recovery-only host zip application from that checkout. The managed host runs it
only for deployment checkpoints. Service images, migrations, catalogs, Console content, and the
source tree in Terraform remain pinned to the original retained application snapshot.

**Guarded teardown revision:** Teardown originally could have reused Terraform destroy from the
current work tree. That would be too broad for source deployment because retained state can be
partial, recovered, or absent after a failed run. The source path instead derives a teardown review
only from retained source evidence: the source intent, source preparation receipt, Genesis marker,
and verified Foundation state handoff. For a recovered Foundation, the operator also supplies its
exact recovery directory. The review requires its recovery review, verified apply receipt,
verified remote-state handoff, and digest-bound private handoff instead of fabricating an ordinary
Foundation receipt. The review names only the application and operations
resource groups from that proof, binds them to the target binding and source run binding, requires
one typed confirmation, deletes only those groups, and then reads back their absence. If any
resource name, digest, target, source, or handoff field cannot be proven, teardown refuses before
any delete call. A partial deletion returns a partial-failure receipt and keeps live teardown
evidence open for operator review.

## Run the command

```bash
git clone https://github.com/dotnetpower/fdai.git && fdai/scripts/deployment/azure/fdai-up.sh --source . --region koreacentral
```

The line works from any directory because `fdai-up.sh` resolves its own checkout. Sign in with
`az login` first; when no Azure CLI session exists, the command starts that interactive sign-in
itself. `fdai-up.sh` prepares the checkout's locked environment and invokes
`fdaictl provision azure --source <checkout>` with the remaining options. Both entry points run the
same coordinator and produce the same result. Running the command again resumes or upgrades the
same installation. Omitting `--source` selects the separately documented
[Hub-image bootstrap](hub-image-deployment.md), not an implicit source build. A Hub error never
selects this source path automatically.

For a source AKS development installation, `--development-authority-profile <path>` selects one private reviewed profile for the application plan. The coordinator derives its executor, validates the exact target and source revision, and stages neither value until application deployment. The option is unavailable for preparation, preflight, teardown, signed-kit, and non-AKS paths. Omitting it on a rerun preserves a retained profile instead of silently revoking authority; `--clear-development-profile` removes it through a separate exact plan.

The `notifications` add-on on a source AKS installation requires `--notification-recipients <path>`, a private owner-only JSON file `{"recipients": ["name@domain"]}` with at most 20 addresses. Without it, or with it and no `notifications` add-on, the run stops before any Azure effect. The addresses reach the managed host as one private staged file and become only the Terraform `notification_email_recipients` input. They never enter the runtime profile, its digest, a plan review, a receipt, or a log. Only the digest of the canonical list joins the private retained host context, so a later run with a different list fails as drift. Placeholder domains are rejected. The option is unavailable for preparation, preflight, teardown, signed-kit, and non-AKS paths, and for source recovery.

Interactive source deployment uses an append-only installer stream. Each transition writes a
numbered stage heading, exact completed/skipped/remaining counts, and elapsed heartbeats for a
silent long-running operation. Every quiet boundary records a start line, a 10-second
`still working` heartbeat, and an explicit completion or failure line. The stream never clears or
redraws the terminal, so scrollback remains the complete presentation record. It doesn't estimate
provider completion or turn progress into readiness evidence. Each normal source invocation also
writes a private, content-addressed timing receipt with total and per-stage elapsed milliseconds.
The timing record grants no apply authority and never reports deployment readiness.

The workstation needs Bash, `git`, Azure CLI, and `uv`. Selecting the Console add-on also needs
Node.js and npm to build the Console from the committed lockfile. No container engine, GitHub
account, repository secret, workflow, or registered runner is required.

## Entitlement selection

The coordinator selects the entitlement mode once, on the workstation, before any Azure effect:

| Workstation state | Deployment receives | After 30 days |
|-------------------|---------------------|---------------|
| No `secrets/integrity-signing-key.pem` | One Trial record anchored to the installation's creation time | New acting work is blocked and the expiry watermark appears; observation, diagnosis, audit, and export continue |
| Usable integrity signing key | A full-catalog installation entitlement | No change; the entitlement has no expiry |
| Integrity key present but unusable | Nothing; the run stops before any Azure effect | Not applicable |

A usable key is the fixed `secrets/integrity-signing-key.pem` file in the checkout's ignored
`secrets/` directory, the same file that re-signs the framework surface at commit time. It must be
a current-UID, mode-`0600` regular file whose Ed25519 public key matches the tracked
`security/integrity/upstream-signing-key.pub`. Running
`scripts/deployment/release/check-signing-key.py --scan secrets` reports the role each key
satisfies without printing key material. The offline-package signing key never selects full mode.

- **Key custody:** The private key never leaves the workstation. It never enters an image,
  Terraform input or state, a command-line value, a log, or Key Vault. Only the signed entitlement
  moves, through a Key Vault file input under a digest-derived secret name.
- **Binding:** The entitlement and the Trial record bind the installation and deployment digests,
  not the source revision or image digest. Upgrades and restarts neither invalidate a full
  entitlement nor renew a Trial, and a lost Trial record returns with its original activation time.
- **Shared key:** The same key signs the framework-surface manifest and licensing documents. Its
  compromise affects both, and after a rotation the key holder reruns the deployment to re-issue
  the entitlement.
- **Mode change:** A later run with a usable key replaces Trial with the full entitlement without
  reinstalling. A later run without a key keeps an installed entitlement; omission never revokes it.
- **Authority:** Entitlement moves only the capability `available` axis. Promotion, RBAC, risk,
  human approval, executor identity, and effect verification stay independent, as
  [Capability Licensing](../fork-and-sequencing/capability-licensing.md#the-rule-that-makes-this-safe)
  requires.

## After the Trial ends

When the Trial ends, Core blocks new acting work at the next decision without a restart, while
observation, diagnosis, audit, and export continue. Every Console view then shows a persistent
watermark in the lower-right corner, like an unactivated desktop operating system, and every
Operator API response carries the same state. No setting, data change, or redeployment hides it;
only a full entitlement does. [Capability Licensing](../fork-and-sequencing/capability-licensing.md#trial-expiry-watermark)
owns the exact contract.

## What the command builds

| Input | Source path behavior |
|-------|----------------------|
| Service images | Built from a verified snapshot of the exact commit by up to three concurrent operations in the deployment's own registry, tagged `sha-<commit>`, and deployed by digest |
| Dependency images | Imported by pinned digest into the deployment's registry |
| Console | Built from the checkout and published only when the Console add-on is selected |
| Terraform | Uses `terraform` on `PATH` only when it matches the committed binary digest; otherwise downloads the pinned `linux_amd64` release once and keeps it only when both the archive and binary digests in `infra/genesis-runner-image/toolchain.json` match |
| Runtime support environment | The committed `Cargo.lock` closure and the snapshot's workspace wheels, prepared on the workstation as one digest-bound archive and installed on the managed host by hash only |
| Kubernetes client tools | The kit's pinned `kubectl` and `kubelogin` releases, downloaded on the managed host and kept only when the committed digests match |
| Terraform providers | Resolved from the public Terraform registry under the committed lock files |
| Database | `postgres-flex` (default) or, with `--database postgres-aks` and at least four user nodes, the in-cluster PostgreSQL stage from the checkout's database root with the imported pgvector image; then migrations and authoritative catalogs from the checkout, followed by Trial initialization |
| Provenance | Recorded in the private run receipt as `operator-selected-source`, never as a signed release |

The source path never creates a signed kit, deployment bundle, bundle signature,
deployment-control package, signed wheelhouse, runtime release manifest, appliance, runner or host
image, SBOM, provenance or attestation statement, TUF metadata, or published release or image. It
never requires a protected branch, CI result, public GHCR package, or maintainer. The signed
offline package in [Disconnected Deployment](disconnected-deployment.md) is the only installation
artifact that FDAI signs. [Installable Deployment CLI](installable-deployment-cli.md#source-image-stage)
owns the image stage's claim, readback, and recovery rules.

## Stage order

1. Read the human target from the active `az login` session and confirm the subscription.
2. Admit one clean committed checkout and pin its snapshot.
3. Select the entitlement mode on the workstation.
4. Run the read-only provider, policy, quota, and SKU preflight.
5. Plan and apply the platform under the selected runtime and provisioning profiles.
6. Build the service images, import the dependency images, and read back every digest.
7. Run migrations and catalogs, and initialize the Trial record at the installation's anchored
   activation time when none exists.
8. In full mode, issue the installation entitlement and store it through Key Vault.
9. Plan and apply the services by digest, and publish the Console when it is selected.
10. Verify health, run the initial inventory, and require a second zero-change plan.
11. Report `deployment_ready`, the entitlement mode, and the Trial end date without secret values.

Independent reads and builds may run concurrently. Approval, apply, migration, entitlement writes,
and activation stay serial. Every apply keeps the claim-before-effect, verification-only recovery,
and no-repeated-ambiguous-apply rules in
[Installable Deployment CLI](installable-deployment-cli.md#approval-and-recovery).

## Honest limits

- **Tamper-evident, not tamper-proof:** The Trial check and the watermark's decision and rendering
  belong to the signed framework surface, so changing them requires modifying signed code, which
  verification against the upstream-signed manifest exposes. The Console shell that mounts the
  watermark is ordinary Console code, and nothing stops an operator who controls the source and
  runtime from running modified code. The Trial is an evaluation boundary, not copy protection.
- **No reinstall detection:** Tearing down an installation and deploying a new one starts a new
  Trial. FDAI runs no global activation service.
- **Builder availability:** Remote image builds need the registry build service in the target
  subscription. When it is unavailable, the run stops with fixed guidance before any service apply
  rather than falling back to another image source.
- **Operator-selected source:** A source installation proves which commit the operator selected,
  not that a publisher released it.

## Related docs

| To learn about | Read |
|----------------|------|
| Delivery status and remaining work | [Implementation ledger](../../roadmap-implementation/deployment/source-deployment.md) |
| Installation paths and their limits | [FDAI Constitution Article 1](../architecture/fdai-constitution.md#article-1-purpose-and-scope) |
| Trial, tokens, and the installation entitlement | [Capability Licensing](../fork-and-sequencing/capability-licensing.md) |
| `fdaictl` commands, approval, and recovery | [Installable Deployment CLI](installable-deployment-cli.md) |
| AKS or Container Apps and database placement | [Runtime Deployment Profiles](runtime-deployment-profiles.md) |
| Where Terraform runs and how it is reached | [Provisioning Execution Profiles](provisioning-execution-profiles.md) |
| The signed offline package | [Disconnected Deployment](disconnected-deployment.md) |
| Step-by-step user instructions | [Deploy Quickstart](../../user-guide/deploy-quickstart.md) |
