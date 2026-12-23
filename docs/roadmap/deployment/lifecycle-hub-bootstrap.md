---
title: Lifecycle Hub Bootstrap
---
# Lifecycle Hub Bootstrap

Use the Lifecycle Hub's local Bootstrap mode to prepare a first FDAI installation through a web
interface. A separate customer-side executor reuses the existing deployment CLI and Terraform;
the Hub interface never receives Azure tokens or Terraform state.

> **Scope:** This is an entry surface for existing installation paths, not a fourth distribution
> path. It does not create a Lite runtime, enroll an installation automatically, or qualify an
> Azure deployment. Local implementation and operational acceptance are separate.

## Design at a glance

One Python command starts two local processes: the Hub setup interface and its customer-side
executor. Neither requires the FDAI Runtime or Hub PostgreSQL to start. Private setup records
are not a replacement for the authoritative Hub database, Terraform state or installation journal.

| Component | Responsibility |
|-----------|----------------|
| Hub Bootstrap interface | Display setup state and exact reviews; submit typed requests and decisions |
| Customer-side executor | Own Azure authentication and run existing preparation, approval, deployment and verification |
| Existing deployment engine | Preserve artifact trust, target bindings, Terraform plans, migration and recovery controls |
| Managed Lifecycle Hub and installation agents | Retain their existing enrollment, ownership, scheduling and update authority |

The executor is a first-install precursor, not another long-lived lifecycle owner. A completed
installation is not automatically adopted by a Lifecycle Agent. Existing ownership acceptance and
state handoff remain separate governed operations.

## Start the local interface

The Pure-Rust `fdai-hub` binary serves the local Bootstrap UI (`/setup`) and API (`/setup/api/*`)
without requiring Python or Node.js. For quick test onboarding from the single global Release Hub
(`https://hub.msfdai.com`), operators can install the verified binary with one command:

```bash
curl -fsSL https://hub.msfdai.com/install | sh -s -- --tool fdai-hub
fdai-hub start \
  --runtime aks \
  --database managed \
  --region <azure-region> \
  --release-hub https://hub.msfdai.com
```

The installer verifies each binary's SHA-256 checksum against both the `X-FDAI-SHA256` response
header and `/v1/downloads/manifest` before placing it in `$HOME/.local/bin`. For production
installations, supply your independently trusted Ed25519 Release public key via
`--hub-public-key /trusted/release-hub-public.pem` (or `FDAI_HUB_PUBLIC_KEY`); catalog content
never replaces that trust root.

The launcher accepts `--runtime aks|aca`, `--database managed|self-hosted`, `--region <region>`,
`--network-mode public|private-backends|full-private`, and `--mode production|test`, keeping
compute and PostgreSQL co-located in the same Azure region.
In `/setup`, operators can also select the network isolation profile before plan approval:
`public` (default compatibility), `private-backends` (ACR Premium, PostgreSQL, and Storage over
Private Endpoints with `publicNetworkAccess` disabled and VNet-internal DB migrations, while
keeping Console HTTPS + Entra Easy Auth with optional CIDR allowlisting), or `full-private`
(backend Private Endpoints plus internal-only ACA with Private DNS or AKS private cluster,
requiring VPN/Bastion/VNet access). Both private profiles support automatic Private DNS Zone
creation or reusing an existing central Private DNS resource group (`--private-dns-mode existing`).
`/setup` and `/setup/api/*` remain fail-closed when remote Hub mode is active.

## Complete installation

1. Select **Azure sign-in**. The executor synchronizes the operator's local `~/.azure` cache into
   its private profile, supports an optional tenant ID or domain input and device-code sign-in for
   headless terminals, and filters out tenant-level placeholder accounts. Microsoft handles
   authentication; no token is sent to the Hub.
2. Review the active Azure CLI subscription and the launcher-bound cost ceiling, signed
   image source, and continuous non-destructive approval mode (read-only in the browser).
   Select the target **Azure region** (defaulting to the launcher `--region` value) from the
   reviewed Azure public-region list; resource group defaults, naming previews, and co-located
   database placement follow the selected region. To change the subscription, stop Bootstrap,
   select the intended subscription with Azure CLI, and restart. To change another launcher-bound
   value, reset an unapplied setup and restart with the reviewed option.
3. Choose **AKS** or **Azure Container Apps (ACA)** and the same-region PostgreSQL hosting model
   (**Managed PostgreSQL Flexible Server** `postgres-flex` or **Self-hosted PostgreSQL 16**
   `postgres-aks`/`postgres-aca`), then select **Deploy FDAI Console**. The server rejects
   cross-runtime database mismatches (`aks` + `postgres-aca`, `container-apps` + `postgres-aks`),
   creates an exact digest-bound review with a 15-minute expiry, and requires CSRF + confirmation
   before approval. Both runtimes use signed Release Hub images and the independently supplied
   Ed25519 public key. Explicit source installation remains available through the existing
   deployment CLI and is not a browser option.
4. The 15-stage ordered lifecycle panel and progress bar track real-time
   checkpoint and sub-phase progress from the customer executor.
5. Review required checkpoints. In default `continuous` mode, non-destructive checkpoints advance
   automatically once preparation is authorized, while any plan that deletes or replaces resources
   pauses for explicit confirmation. Before any Azure resource mutation occurs, `Reset setup` can
   clear the retained pre-apply configuration so the operator can select another region or target.
6. Wait for application initialization and independent verification. The UI shows ready and enables
   the verified HTTPS Console link only when the existing engine reports `deployment_ready=true`
   and the publication receipt digest matches.

Missing Azure CLI, launcher-bound trust, source tools, permissions, capacity or artifacts produce explicit
blockers. The interface does not acquire subscription privileges, create an Entra application
without permission, weaken a trust check, or silently switch to source builds. The existing signed
offline CLI installation path stays unchanged; this screen does not imply offline onboarding.
The selected support checkout also needs the Bootstrap approval adapter. An older Release without
that protocol is an explicit compatibility blocker, not permission to simulate terminal input.
Hub-image installation keeps the existing minimal, self-reported Release Hub deployment request;
that record is not verified ownership, enrollment or installation success.

## Failure, restart and recovery

Closing the browser does not submit another request or stop the executor. Keep the launcher host
running during installation. One kernel lock prevents duplicate launchers, and the executor
serializes jobs and publishes a current-process heartbeat.

An expired review, dead executor, missing private state, failed verification or uncertain effect
is not success. Restarting preserves the request and original engine records without automatically
replaying effects. Explicit resume uses the retained configuration and existing readback/recovery
path; it cannot change the installation target or artifact source. A changed plan requires its own
current decision.

Do not delete the state directory to clear a failure. It contains installation evidence and
executor-private authentication material. It should remain outside source control, readable only
by its owner. Raw Terraform state, credentials and logs are not exposed through the HTTP API.
App-version rollback, infrastructure recovery and database restoration remain distinct operations.

After verification, Azure-hosted FDAI keeps running when Bootstrap exits. Scheduled managed
updates still need the existing enrollment, accepted ownership and installation Agent prerequisites.
Bootstrap never adds a mandatory per-version update button to a preauthorized lifecycle.

## Design critique and revision

The initial option embedded Azure execution in the Hub server and treated an install click as
blanket approval. It also made a heavyweight deployment portal a prerequisite for installation.
The revised design separates processes, reuses exact decision validators through an explicit
confirmation source, retains private state and heartbeats, and starts without a runtime database.
Release-pinned support source acquisition is distinct from source image builds and never downloads
a trust key beside the catalog as proof of trust.

The local interface accepts exact loopback Host/Origin bindings, bounded JSON, authenticated
sessions and cross-site request forgery protection. Unknown assets and request fields are rejected.
Only bounded setup metadata reaches the interface; diagnostics and credentials stay with the
customer-side executor. The minimal wizard surfaces the authenticated operator identity, required
Azure permission checks with progressive disclosure, explicit runtime platform (`aks` or
`container-apps`) and database placement (`postgres-flex` or `postgres-aks`) choices, a compact
target and connection summary card during active and completed phases, and per-stage start,
completion, and duration telemetry across all 15 stages. Native ownership or enrollment cannot be
inferred from local installation.

## Related docs

| To learn about | Read |
|---------------|------|
| Existing lifecycle authority | [Hub-managed lifecycle](hub-managed-lifecycle.md) |
| Signed image bootstrap | [Release Hub image deployment](hub-image-deployment.md) |
| Explicit source installation | [Source deployment](source-deployment.md) |
| Implementation evidence and limitations | [Bootstrap ledger](../../roadmap-implementation/deployment/lifecycle-hub-bootstrap.md) |
