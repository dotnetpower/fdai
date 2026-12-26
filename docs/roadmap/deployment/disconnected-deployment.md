---
title: Disconnected Deployment
---
# Disconnected Deployment

> **Deployment distribution:** The [constitution](../architecture/fdai-constitution.md#article-1-purpose-and-scope) defines three installation paths: the one-command source deployment, the signed offline package, and the [Hub-managed lifecycle](hub-managed-lifecycle.md), which is designed but not yet implemented. Any installation gate in this document that the constitution does not list is superseded and no longer applies.

This document is the single owner for deploying FDAI into a network that blocks public internet
egress - a regulated financial tenant, a sovereign enclave, or a fully air-gapped site. It states
what the repository already supports, what an operator must supply, and which gaps still block a
fully disconnected install.

> **Scope:** Azure is the implemented target. This document does not restate the private-networking
> Terraform layer ([deploy-and-onboard.md](deploy-and-onboard.md)), the artifact contracts
> ([installable-deployment-cli.md](installable-deployment-cli.md)), or the profile selection rules
> ([provisioning-execution-profiles.md](provisioning-execution-profiles.md)). It sequences them.

> **Current state (2026-12-26):** The Rust commands don't implement this design. `fdai-up.sh` and
> `fdaictl provision azure` run `deploy-console-azure.sh`, either with signed Release Hub images or with
> images built from the checkout. Nothing builds, verifies, or installs an offline kit, and
> `--offline-kit` is refused. To install FDAI today, use the
> [Deploy quickstart](../../user-guide/deploy-quickstart.md).

## Design at a glance

"Disconnected" is not one setting. Two independent properties decide how much of this document
applies, and a tenant can sit anywhere in the resulting grid.

| Property | Values | What it decides |
|----------|--------|-----------------|
| **Azure reachability** | private endpoints, or none at all | whether the control plane can call the management plane, the secret store, the event bus, and the state store |
| **Public artifact egress** | allow-listed, mirrored, or none | whether the public package index, the Terraform registry, and public container registries are reachable |

Most regulated tenants land on **private Azure reachability with no public artifact egress**: the
control plane works normally over private endpoints, while every runtime artifact and install input
must come from an internal mirror or signed media. A true air gap - no Azure reachability either -
is a narrower profile covered under [Full air gap](#full-air-gap).

## Private Azure, no public egress

The private Azure infrastructure path is implemented. The offline distribution and CLI path remains
in progress, as recorded in the ledger above.

### Prepare a complete local artifact set

Use an independently trusted installation of `fdaictl` and verification keys delivered through
the approved trust process. Keys supplied with an untrusted kit cannot bootstrap trust in that kit.
The production root ceremony and release eligibility remain separate prerequisites.

On the connected release host, describe prebuilt OCI archives and their supply-chain evidence for
one runtime v2 directory before signing the outer kit. The private build descriptor uses relative
paths below the source root and pins every archive, SBOM, provenance, and OCI manifest digest.

```bash
uv run --project packages/deployment-cli python \
  scripts/deployment/release/build-runtime-release.py \
  --source-root /private/release-inputs \
  --descriptor /private/runtime-release-build.json \
  --deployment-bundle /private/fdai-deployment-bundle-0.1.0.tar.gz \
  --output /private/runtime-release
```

The builder performs no download, image build, signature, attestation, registry call, or Azure
operation. It accepts only prebuilt inputs, validates the six OCI archives, and publishes a closed
tree with `production_release_eligibility=unverified`. Release policy must independently establish
the source and evidence eligibility before staging and signing that tree.
For a complete kit, pass `--runtime-descriptor` and `--runtime-source-root` to the staging script.
It creates the exact signed deployment bundle first and gives those bytes to the runtime builder,
avoiding a circular dependency on a bundle produced by a different signing attempt.

```bash
fdaictl offline prepare \
  --offline-kit /media/fdai-kit \
  --release-root /trusted/release-root.pub \
  --bundle-public-key /trusted/bundle-key.pub \
  --profile /private/offline-profile.json \
  --source-commit <git-sha> \
  --work-dir /private/fdai-preparation \
  --output json
```

The profile selects `offline`, a target binding, and a positive monthly cost ceiling. The work
directory must not exist. Preparation makes no Azure, registry, model, or workflow calls and never
executes an archive. A toolchain-only kit is rejected.

Complete preparation requires `runtime/release.json` with schema `fdai.runtime-release.v2`.
Legacy v1 inventories remain readable and stageable for inspection, but cannot pass complete
preparation because they do not declare the required sidecars:

| Field | Required content |
|-------|------------------|
| `source_commit`, `platform_tag` | Exact source revision and supported Linux CPU platform |
| `deployment_bundle_sha256` | Digest of the matching signed deployment bundle archive |
| `services` | Exactly Core, Operator, ingestion API, document worker, and isolated Executor |
| Each service | Local archive, SBOM, provenance paths and their SHA-256 digests; OCI image digest |
| `sidecars` | Exactly `clamav`, with the same archive, SBOM, provenance, and image-digest fields as services |
| `console`, `deployment_support` | Local archives and SBOMs with SHA-256 digests |

Every payload path is under `runtime/`. Missing, extra, linked, duplicate, mismatched, and
oversized inputs are rejected. Existing kit limits remain 512 MiB per file and 8 GiB total;
larger release layouts need a reviewed format change, not disabled bounds. V2 staging and
preparation validate each image's OCI layout, blob hashes, manifest digest, and CPU platform without
extracting or executing layers. Service images must also carry the declared FDAI source revision.
Dependency images do not inherit that revision: their content is digest-bound, not source-attested.
The layout retains the registry manifest bytes. It accepts either the OCI image media family or the
family-consistent Docker schema 2 manifest, config, and gzip-layer media types emitted by the
protected publisher. Schema 1, mixed families, and foreign layers remain blocked, so
`image_digest` stays bound to the original registry and provenance subject rather than a conversion.
Provenance and SBOM semantics, layer contents, Console configuration, and migration completeness
still require independent validation.
OPA is embedded in the Core image and already included as a deployment-tool binary in the kit;
it is not an additional deployed sidecar.
The ACR adapter can publish the validated dependency without inventing an FDAI source revision.
Its receipt uses `source_commit=None` and requires the same exact manifest GET readback as service
publication. Both remain low-level protected-executor APIs; a prepared inventory does not authorize
an upload or establish dependency provenance.

Release engineering passes `--runtime-release <directory>` to `stage-offline-kit.sh` to include
this inventory and its real local payloads before the kit SBOM and signature are generated.
This option requires a clean checkout matching the inventory revision. It does not download or
build runtime images, generate their provenance, or replace the protected release gate.

Only a fully checked private snapshot is published at `prepared/`. Its `preparation.json` binds
the profile, target, cost ceiling, source, kit, runtime inventory, deployment bundle, and genesis
manifest. The `fdai.offline-preparation.v2` receipt also binds the six checked image digests.
`state=prepared` and `subscription_ready=false` mean inputs are prepared, not installed.
Preparation does not estimate cost or produce an executable approved Terraform plan.

Offline preparation performs no deployment. The public CLI exposes no workflow-dispatch path;
`fdaictl provision azure --offline-kit` and the deployment appliance own live installation. The
complete path still needs approved Foundation creation, private state handoff, application
deployment, database initialization, authenticated Console readback, complete initial resource
discovery, and independent final readiness. See
[Subscription Genesis Provisioning](subscription-genesis-provisioning.md).

The packaging host can add `--with-runtime-wheels` to include the locked support interpreter
inputs under `support/python/`. `fdaictl offline install-support` authenticates those inputs,
installs them without package indexes or caches, and verifies actual installed versions.
This is deployment tooling, not a co-hosted replacement for the five runtime services.
The signed support inventory is closed to service contracts plus those five distributions.
Optional independently shipped services such as System Knowledge are excluded; the shared GitHub
authentication library may appear only as a transitive support package.
See the [CLI installation commands](../../../tools_rs/fdai-deployment-cli/src/).

### Bind a generic Console build at installation

The packaging host runs `npm --prefix console run build:offline`. The output is
`console/dist/offline/`; local env files and process `VITE_*` values are excluded. The build
requires installation-time bindings and does not fall back to local API defaults when they are
absent. The installer host does not need npm to configure these prebuilt files.

Copy the build to a current-user mode-`0700` staging directory and prepare a mode-`0600` settings
file under a private directory. Then run:

```bash
fdaictl offline configure-console \
  --directory /private/console \
  --settings /private/console-settings.json \
  --output json
```

The settings schema is `fdai.console-runtime.v1`, with exactly `operator_api_base_url`,
`ingestion_api_base_url`, `tenant_id`, `spa_client_id`, and `api_scope` in addition to
`schema_version`. API URLs use HTTPS without credentials or query strings, identifiers are UUIDs,
and the scope uses `api://<API-application-id>/<scope>`. These values are public configuration,
not secrets or role grants. The [CLI README](../../../tools_rs/fdai-deployment-cli/src/) includes
a synthetic example.

The command atomically replaces only the shipped `fdai-config.js` placeholder. An identical
repeat is a no-op; a tenant or endpoint change requires a fresh build copy. The runtime overlay
forces Entra authentication even if old build-time bypass flags are present, and the hosting
configuration marks this file `no-store`. Configuring bytes does not create Entra registrations,
publish the site, configure API CORS, or verify authenticated access.

### Boot an offline execution host

Set `runner_bootstrap_mode = "offline"` and supply a version-specific `runner_source_image_id`
in the bootstrap inputs. Both GitHub registration fields remain empty. Offline mode uses the
prebuilt image with no cloud-init downloads; online defaults are unchanged. The image needs the
approved toolchain and must contain no cached credentials. Network access and image attestation
still require independent checks. `enable_public_egress` remains a separate, explicit choice.
See the [bootstrap README](../../../infra/bootstrap/README.md).

Fresh platform plans may set `generate_initial_postgres_password = true` with a null
`postgres_admin_password`. A sensitive 32-character credential is generated only by the approved
private-host apply and retained in private state. Keep this selection stable; changing an existing
server to generated credentials is a separately reviewed rotation, not a silent first-install retry.

### 1. Provision every service privately

Set `enable_private_networking = true`. The deploy provisions a virtual network, private endpoints,
and linked private DNS for the secret store, both event-bus shards, the state store, blob and data
lake storage, and the model endpoint. Add `enable_private_postgres = true` for the delegated-subnet
state-store mode.

Set `acr_sku = "Premium"` as well. Private link is a Premium-only registry capability, so a Basic or
Standard registry deliberately stays public: closing it without a private path would break every
image pull. With Premium, the registry loses public network access and receives its own private
endpoint.

The core engine and executor have no public inbound endpoint in any profile. Ingress is the event
bus, and egress is default-deny with an allow list
([security-and-identity.md](../architecture/security-and-identity.md)).

### 2. Deploy from inside the network

A private-only secret store and a private state account are unreachable from an operator
workstation. `terraform apply` MUST run from a host with network line-of-sight to those endpoints -
a self-hosted runner or a jumpbox inside the virtual network. The `infra/bootstrap` layer stands up
that durable hub, and `scripts/deployment/azure/check-runner-egress.py` records which allow-listed
hosts the runner can actually reach, so a plan carries evidence of its own network position instead
of an assumption.

That layer creates one outbound path by default - a NAT gateway with a static public IP - because a
GitHub-registered runner has to reach GitHub, the management plane, and the identity plane. A closed
network sets `enable_public_egress = false`: no public address is created at all, the host is a
jumpbox rather than a registered runner, and the tenant supplies its own approved route to the
management and identity planes.

Mirror or import the prebuilt signed runtime images from the same host once the registry is private.
The operation verifies the source manifest and reads back the identical destination digests. It
never builds, retags to a mutable reference, or changes image bytes.

### 3. Point every artifact input at an internal mirror

| Input | Mechanism |
|-------|-----------|
| Runtime and dependency images | The signed runtime manifest names every accepted sha256 digest. The internal mirror changes only the registry location and must return the same manifest digest. |
| Python packages | `infra/modules/preflight-toggles/python_index_url` emits the package-index configuration for an internal feed |
| Registry pulls at deploy time | `infra/modules/preflight-toggles/registry_source` switches from the public default to an internal registry mirror |
| Terraform providers | the offline kit ships a pinned provider mirror, and offline mode blocks fallback to the public registry |

The upstream release gate rejects a base image that loses its digest pin or hardcodes a registry
host, so the mirror seam cannot decay into an unpinned pull. Tenant provisioning consumes that
release evidence and does not rerun the build.

### 4. Deliver the CLI and bundle as a signed offline kit

The release scripts are intended to stage the kit on a connected host with
`scripts/deployment/release/stage-offline-kit.sh`, which collects the `fdai-deployment-cli` wheel and every
transitive wheel, the signed deployment bundle, the pinned Terraform binary and provider mirror,
the policy engine binary, and the software bill of materials, then signs the result with
`scripts/deployment/release/build-offline-kit.py`. The signed bundle also carries the reviewed
`config/agent-stewardship.yaml` and `config/architecture-review.yaml` that catalog materialization reads during migration.
`stage-offline-kit.sh` pins the same Terraform version as
[the Genesis runner image toolchain](../../../infra/genesis-runner-image/README.md#supported-toolchain),
so a kit staged after `fdai-up.sh` applies it never ships an executable older than the
`check-runner-terraform.sh` floor that protected workflows enforce.
The manifest is minted from the staged tree, so
it cannot attest to content the verifier would reject, and the release private key never enters the
kit.

To identify which local private key matches the packaged release and bundle roots, run
`scripts/deployment/release/check-signing-key.py --key <path>`. It prints only fingerprints and
roles. A match names the `build-standalone-deployment-kit.sh` option that accepts the key:
`--signing-key`, `--release-key`, or `--bundle-key`. `fdai-up.sh` no longer accepts a signing key.

The target disconnected command, `fdaictl provision inspect`, verifies the signature before parsing the
manifest, binds the exact CLI and platform version, rejects symlinks and extra files, and streams
every digest. Presence is never trust: an unverified kit stays `candidate`, and rejected content is
`incomplete`.

The kit's CycloneDX document names every file it carries with a SHA-256, which is the half of the
handover that carries the outside supply chain: the Terraform binary, the policy engine binary, and
every mirrored provider with its exact version. A signature proves the document was not altered but
cannot notice a document that describes nothing, so the drill asserts that the SBOM accounts for
every file the manifest lists.

#### Deployment-control package

A deployment-control repair does not require a new complete kit. With `--offline-kit`, the operator
can add `--control-package <signed-wheelhouse.tar.gz>`. The coordinator verifies the detached
Ed25519 signature over `SHA256SUMS` with the package-pinned release root, the exact listed file set,
every file digest, and one pinned `fdai-deployment-cli` wheel. The managed host receives the same
archive, must report the same SHA-256 digest, and installs the CLI into a fresh environment only
from that wheelhouse.

The verified kit still supplies every runtime image, the Terraform bundle, the toolchain, and the
Console. The run binding and managed-host work directory include the control-package digest, so a
changed package requires a new prepared context. The deployment result reports the control-package
digest and version beside the kit source commit. The control package grants no approval, apply, or
runtime authority.

#### Upgrading an existing offline installation

To continue an offline-package installation with a newer signed kit, rerun the same work
directory:

```bash
scripts/deployment/azure/fdai-up.sh \
  --offline-kit <newer-kit.tar.gz> \
  --work-dir <existing-work-dir>
```

The coordinator verifies the newer kit, rotates the previous retained kit snapshot and
managed-host transport archive into local review directories, and keeps the existing Foundation
identity. Foundation variables keep the source revision that created the Foundation. The new kit
source is recorded as the application revision, so application stages and managed-host work
contexts pick up the new Terraform, runtime payloads, and CLI by kit manifest digest. A
non-destructive Foundation plan is approved by the invocation that shows it. A plan that deletes
or replaces an existing resource still requires the existing explicit extra confirmation before
the effect.

### 5. Keep the rule catalog fresh without public egress

The signed deployment bundle already carries the rule-catalog schema, the deployment profiles, and
the risk classification, so a catalog refresh is delivered the same way the code is: as a new signed
bundle. When a tenant wants to run the collection pipeline itself, the fetchers accept a local
directory or a git remote, so an internal mirror of the upstream sources is a supported input.
Public source URLs are not required at run time
([rule-catalog-collection.md](../rules-and-detection/rule-catalog-collection.md)).

An offline kit can also bind one Rule activation profile with
`--rule-activation-profile`, `--rule-activation-profile-id`, and
`--rule-activation-profile-created-at`. The signed manifest covers the exact profile bytes, id, and
source time. `offline prepare` returns the profile digest and the Core environment bindings needed
to reconcile that reviewed membership into the deployment-local PostgreSQL generation. It does not
apply the profile or grant enforcement authority during preparation.

### 6. Expect degraded evidence, not fabricated evidence

Restricted egress changes what the control plane can observe, and every fallback is ordered and
fails closed:

- **Inventory**: the resource-graph query path first, then a validated private-link management
  route, sharded management list operations, an authoritative scoped inventory, activity-log
  continuity, and finally a signed declarative snapshot. A failed path keeps the last complete graph
  and marks it stale; it never publishes an empty graph.
- **Identity**: override `FDAI_ENTRA_JWKS_URI` when the tenant discovery endpoint is unreachable
  ([user-rbac-and-identity.md](../interfaces/user-rbac-and-identity.md)).
- **Adaptive decisions**: when the model path is unavailable, adaptive capabilities report
  unavailable and the affected work stays deterministic-only. Autonomy degrades; it never fails open.

## Provisioning an image-delivered distribution

A service runtime image does not provision Azure infrastructure: it excludes `infra/` and
Terraform and starts one service. A **deployment appliance** is a different image. It embeds the
installed CLI and optional deployment payloads, then starts standalone deployment from inside the
approved network. It is not a Python package format or a package-assurance requirement.

The simplest closed-network handover is the signed Python wheelhouse plus deployment payloads
selected by the deployment owner. An OCI appliance may combine those inputs for convenience, but
its construction and execution are optional.

| # | Step | Tool | State |
|---|------|------|-------|
| 1 | Optionally load an appliance | OCI-compatible container tooling | optional convenience |
| 2 | Authenticate to Azure | Interactive Azure CLI user or appliance Managed Identity | implemented entry-point selection |
| 3 | Start standalone deployment | Installed CLI or optional appliance entry point | implemented |
| 4 | Create or verify the Foundation | Local coordinator plus `infra/genesis-foundation` | implemented exact-plan and Bastion path |
| 5 | Import runtime images and plan the application | Managed host inside the VNet | implemented with digest readback |
| 6 | Apply, migrate, and start services | Managed-host Terraform and migration support | implemented |
| 7 | Verify deployment readiness | Service health and second zero-change plan | implemented; broader subscription assurance remains separate |

The appliance resolves the Terraform binary and provider mirror from the *signed manifest*, so a
tree added beside the embedded kit cannot decide what executes. Its CLI configuration excludes
every direct provider source, so a missing mirror entry fails the plan rather than reaching the
public registry. Only allowlisted authentication variables reach Terraform, and every apply uses
the exact reviewed binary plan and its SHA-256 digest.

Executing content from a kit demands stronger evidence than reporting on one. `provision inspect`
still has no trust-root override and still reports `candidate` for an unverified kit, because an
operator can weigh that judgement. `provision plan` cannot: it verifies the kit against a supplied
release root and refuses to plan when that fails. Once the root ships pinned in the wheel,
`--release-root` becomes an override that planning accepts and inspection still does not.

Tenant deployment accepts only `manual` transport. The public CLI has no GitHub workflow dispatch
commands. GitHub may build and publish the appliance, but it is not reachable or trusted as a
deployment executor inside the target environment.

## Rehearsing the whole path with no network

`scripts/deployment/release/airgap-drill.sh` defines the two-phase handover rehearsal a customer
should receive for the toolchain. The dedicated CLI verifier is available; prior drill evidence is
recorded in the deployment CLI ledger. The stage phase runs the
real `stage-offline-kit.sh` with throwaway keys, so a green drill exercises the release path itself
rather than a second copy of it. The verify phase re-runs every disconnected step inside a network
namespace that has no route and no name resolution.

Run the explicit complete mode when a runtime v2 directory is available:

```bash
bash scripts/deployment/release/airgap-drill.sh \
  --runtime-descriptor /private/runtime-release-build.json \
  --runtime-source-root /private/release-inputs \
  --require-runtime
```

Without those options, the script retains its historical toolchain-only rehearsal and says that
runtime preparation was not exercised. That result is not complete-release evidence.

The verify phase asserts, in order: the namespace really has no egress or DNS; the signed kit
verifies; the signed bundle verifies; `terraform init` resolves every provider from the kit mirror
alone; `terraform validate` accepts the bundle; `terraform test` evaluates the plan graph through
mocked providers; the same `init` **fails** without the mirror; `fdaictl license inspect` resolves
entitlement; and `fdaictl provision plan` - the command an operator actually runs - reaches the same
place on its own, with deployment input as the only thing still missing. Step seven is the control
that matters: without it, a cached plugin directory could pass the drill while proving nothing.
Step nine requires that an unresolved provider, or any reach toward the public registry, fails the
drill, so a broken mirror pin cannot pass as a missing variable.

The drill is repeatable. `--skip-stage` re-verifies against an existing kit, and the bundle tree is
unpacked on every run because Terraform writes into it - a drill that only passes once is a
demonstration, not a regression check.

## What the verifiers refuse

Both the kit verifier and the bundle verifier read input that is not trusted yet, so both bound
what they read **before** checking a signature rather than after, refuse metadata reached through a
symlink, and fail on a directory they cannot list. That last one matters more than it looks: path
globbing silently returns what it managed to see, which would let a signer attest to a tree missing
whatever sat under an unreadable directory, and let a verifier accept a truncated tree as complete.

The two verifiers are deliberately symmetric. They guard the same handover, so a gap in either one
is a gap in both.

## The tooling does not reach out

The target `fdaictl provision inspect` command decides connectivity by opening TLS connections to three public hosts.
With `--connectivity offline` it skips that entirely, because the operator has already answered the
question. On a closed network an unnecessary probe is three outbound attempts to explain to a
security team, three entries in an egress log, and - where DNS accepts the query but never answers -
a long stall in what was supposed to be a quick local inspection. `auto` still probes, because it
genuinely has not been told.

The complete mode additionally installs `fdaictl` from the authenticated wheel snapshot and runs
`offline prepare` over five service images, ClamAV, Console, and deployment support. It requires a
`fdai.offline-preparation.v2` receipt with six checked image digests and
`subscription_ready=false`. It then installs and reads back every hash-pinned runtime support
distribution with indexes, downloads, source builds, and caches disabled.

The drill stops at plan evaluation on purpose. A real `terraform apply` still needs the tenant's
approved private path to the management plane, and pretending to simulate that locally would be the
kind of claim this design is built to avoid. Its signing keys are throwaway keys under the work
directory and never become repository material.

## Full air gap

A site with no Azure reachability at all can still run the deterministic core. The policy engine is
a static binary inside the image, the rule catalog and ontology are files, and the declarative
inventory adapter serves a hand-authored resource graph through the same `Inventory` contract the
cloud adapter satisfies. What that site does not get is live cloud evidence, so autonomous action on
cloud resources is out of scope by construction.

This profile is **reference only** until the trust root below is established, and a sovereign
deployment additionally requires its own regulatory and residency review
([architecture-review-board.md](../architecture/architecture-review-board.md)).

## What still blocks a fully disconnected install

| Gap | Effect today | Owning document |
|-----|--------------|-----------------|
| A complete eligible runtime release has not been published | Local preparation supports real payload inventories, but cannot manufacture approved images, Console delivery inputs, or their evidence | [Installable Deployment CLI](installable-deployment-cli.md) |
| The trust-root ceremony has not run, so no pinned public root ships in the wheel | inspection can never report a verified offline kit; it stays `candidate` or `review` | [offline-trust-ceremony.md](../../runbooks/offline-trust-ceremony.md) |
| Offline application execution is not composed | Public-artifact workflow dispatch is blocked; a verified snapshot alone cannot deploy the application | [subscription-genesis-provisioning.md](subscription-genesis-provisioning.md) |
| Bootstrap apply orchestration and teardown remain target behavior | the operator drives the exact-plan approval and apply by hand | [installable-deployment-cli.md](installable-deployment-cli.md) |
| No self-hosted model adapter | a site with no cloud reachability has no adaptive path at all | [tech-stack.md](../architecture/tech-stack.md) |

Framework-surface and offline artifact verification are network-independent. Production trust
bootstrap and complete new-subscription runtime installation remain separate, open requirements.

## Related docs

| To learn about | Read |
|----------------|------|
| Delivery status and remaining work | [Implementation ledger](../../roadmap-implementation/deployment/disconnected-deployment.md) |
| The private-networking Terraform layer and hardening knobs | [deploy-and-onboard.md](deploy-and-onboard.md) |
| Offline kit contracts, build, and verification | [provisioning-execution-profiles.md](provisioning-execution-profiles.md) |
| The CLI facade, signed bundles, and exact-plan apply | [installable-deployment-cli.md](installable-deployment-cli.md) |
| Establishing and rotating the offline trust root | [offline-trust-ceremony.md](../../runbooks/offline-trust-ceremony.md) |
| Recovering from a rejected kit or a blocked plan | [deployment-recovery.md](../../runbooks/deployment-recovery.md) |
| Offline upgrades through a Target Hub | [Hub-Managed Lifecycle](hub-managed-lifecycle.md) |
