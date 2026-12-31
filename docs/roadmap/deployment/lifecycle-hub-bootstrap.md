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
`--network-mode public|private-backends|full-private` (default: `private-backends`), and `--mode production|test`, keeping
compute and PostgreSQL co-located in the same Azure region.
In `/setup`, operators can also select the
[network isolation profile](#private-network-profiles) before plan approval.
`/setup` and `/setup/api/*` remain fail-closed when remote Hub mode is active.

## Private network profiles

`public` is the default. The two private profiles place ACR Premium, PostgreSQL, Storage and Key Vault behind
Private Endpoints, disable `publicNetworkAccess`, run DB migrations inside the VNet, and give the
Console and the always-on Hub internal ingress only. They differ only in the AKS control plane:

| Profile | Console and Hub ingress | AKS API server |
|---------|-------------------------|----------------|
| `private-backends` | Internal ACA environment or internal load balancer | Public |
| `full-private` | Internal ACA environment or internal load balancer | Private cluster |

Browsers reach a private installation through a VPN, Bastion or a peered VNet that resolves its
private DNS zone. Both profiles create Private DNS Zones or reuse a central Private DNS resource
group (`--private-dns-mode existing`).

### Outbound path

A private VNet has no default outbound access, so every new private installation must choose a path:

| `--egress-mode` | Outbound traffic | Public IPs created | Required for a plan |
|-----------------|------------------|--------------------|----------------|
| `udr` | A route table sends all traffic to the hub load balancer or firewall | None | `--hub-vnet-id`, `--egress-next-hop-ip` |
| `nat` | A NAT gateway in the FDAI resource group | One, for outbound traffic only | None; `--hub-vnet-id` optionally adds the peering |

The hub VNet can be in another subscription. If the signed-in account cannot create the peering,
the run stops and shows one command for each missing side. The FDAI side also needs `peer/action` on
the hub VNet, so a Network Contributor on both VNets runs them, then the operator tests again.

The operator can name both peerings in Step 2 (`--hub-peering-name` and `--fdai-peering-name` of the
deploy script). The form fills in `<FDAI VNet>_to_<hub VNet>` and the reverse, and both follow the VNet
names until the operator changes them. Without these options the script picks its own names.
The form also lists the peerings that already connect the hub to a VNet of the target subscription and
region. Selecting one sets the resource group and the VNet of the installation to that VNet, and its
names cannot be edited, because Azure allows one peering for each pair of VNets. Every run finds a peering by the VNet it
points to, never by its name, so a peering that somebody created again under another name is used as
it is. When its name differs from the entered one, or its settings block forwarded traffic, the check
shows a warning. If the hub side was deleted, the run creates the FDAI side again. If the FDAI
side was deleted, the hub side carries no traffic and Azure cannot connect it again. The run deletes it
only when it has the name of this installation, and creates both sides again. It never deletes another
peering on the hub: it stops and prints the command for the hub administrator. The hub check reports
both cases before the first change. A name that belongs to a peering with another VNet also stops the run before it creates
or changes a peering.

Step 2 finds both `udr` values. With a private mode and `udr` or `nat`, the server runs one read-only
Azure Resource Graph search over the subscriptions of the signed-in account. **Hub VNet** lists the
VNets, those with a next hop and a gateway subnet first, without the VNet that this setup creates.
**Next hop** lists only what the hub check accepts: an Azure Firewall, or a Standard internal load
balancer with an HA ports rule on that frontend, with a subnet in the selected VNet. The page
preselects a value only when exactly one fits. **Enter manually** always accepts typed values, also
when the search finds nothing or has no permission. `fdai-hub start --egress-mode udr` can therefore
leave out `--hub-vnet-id` and `--egress-next-hop-ip`, but it rejects a malformed value. A plan, the
hub check and every later step need both values.

An installation that predates this choice keeps its ingress and outbound path. Select
**Keep an existing installation unchanged** to update it. Only such a `private-backends`
installation still accepts Console allowlist CIDRs, because the others have no public ingress.

### Test the network before the deployment

1. **Check hub connection** in Step 2 reads the hub VNet, peering, address ranges and next hop. It
   creates nothing. The same results appear in the preflight list, where a failed check means that
   the setup is not ready for a plan.
2. **Network test** in Step 3 creates the resource group, VNet, peering and route or NAT
   gateway, then reaches every required address from a temporary container inside the VNet. It needs
   live execution and an explicit confirmation that it creates resources. While it runs, the card
   shows the current step and each address result that is already known. For Container Apps the addresses
   include the two over which a managed identity signs in from the chosen region, such as
   `eastus2.login.microsoft.com` and `control-eastus2.identity.azure.net`. The deployment reuses the
   network. When the test ends, the 15-minute review window starts again.
3. The test is recommended for `udr`, but the operator can skip it. The Dry Run is optional, changes
   nothing in Azure and never needs the test.
4. A live deployment of a `udr` plan without a passing test needs an explicit acknowledgment. The
   server rejects the request without it, and records the acceptance in the audit log.
5. A failed live installation offers the test again when a blocked address can explain the failure: an
   image download, DNS, timeout, private network or unknown cause. The test uses the retained plan,
   needs the same confirmation, and changes neither the record of the failed run nor its resume point.
   Resume waits while the test runs, and never needs its result. A result from before the
   installation is not shown, because it does not explain the failure.

A result is `pass`, `warn`, `fail` or `unverified`, and only `pass` is proof. It counts for the same
subscription, resource group, region, VNet and outbound inputs only. The test is not recommended for
`nat`, because the temporary container cannot prove the NAT path. The firewall whitelist in the review
lists every address that the test contacts.

Example: a spoke deployment with `udr` fails on `mcr.microsoft.com`. The operator adds the firewall
rule from the whitelist, tests again, gets `pass` for every channel, and starts the deployment.

## Application secrets and read scope

- **Key Vault:** every Console installation creates one vault. Each workload identity gets
  `Key Vault Secrets User` on the individual secrets that it uses. Container Apps use Key Vault
  references, and AKS uses the Secrets Store CSI driver with Workload Identity. The installer writes
  values through Azure Resource Manager, so it needs no network path to a private vault.
- **Purge protection:** off by default, with 7 days of soft delete, so that the same names can be
  installed again. The installer recovers a deleted vault of the same resource group and region. It
  never purges one.
- **Read scope:** Step 2 selects where Core gets read roles: a management group (default: root), the
  installation subscription, or named resource groups. The choice is part of the plan digest and
  cannot change on a resume. A missing permission does not block the installation.

The read scope is the upper limit of what FDAI can read. The Console **Monitoring Scope** selects what it
monitors inside that limit and never changes an Azure role. Neither one grants a write role.

Example: an operator selects one management group. Core gets read roles there, and the operator then
selects two of its subscriptions in the Console.

## Complete installation

1. Select **Azure sign-in**. The executor synchronizes the operator's local `~/.azure` cache into
   its private profile, supports an optional tenant ID or domain input and device-code sign-in for
   headless terminals, and filters out tenant-level placeholder accounts. Microsoft handles
   authentication; no token is sent to the Hub.
2. Select the **Target subscription**. The list has the enabled subscriptions that the signed-in
   account can use in the tenant of the active account; the active Azure CLI subscription is the
   default. The choice reaches the server before planning, so the checks, default names and plan use
   it, and the Azure CLI default does not change. Changing it clears the pending plan, the checks and
   the network test result. A retained plan or a resume keeps its own subscription until you reset
   the setup.
   Review the launcher-bound cost ceiling, signed image source, and continuous non-destructive
   approval mode (read-only in the browser).
   Select the target **Azure region** (defaulting to the launcher `--region` value) from the
   reviewed Azure public-region list; resource group defaults, naming previews, and co-located
   database placement follow the selected region. To change another launcher-bound value, reset an
   unapplied setup and restart with the reviewed option.
3. Choose **AKS** or **Azure Container Apps (ACA)** and the same-region PostgreSQL hosting model
   (**Managed PostgreSQL Flexible Server** `postgres-flex` or **Self-hosted PostgreSQL 16**
   `postgres-aks`/`postgres-aca`), then select **Deploy FDAI Console**. The server rejects
   cross-runtime database mismatches (`aks` + `postgres-aca`, `container-apps` + `postgres-aks`),
   creates an exact digest-bound review with a 15-minute expiry, and requires CSRF + confirmation
   before approval. Both runtimes use signed Release Hub images and the independently supplied
   Ed25519 public key. Explicit source installation remains available through the existing
   deployment CLI and is not a browser option.
   Step 3 shows the network test, the Dry Run and the deployment on one screen, and the result of a
   finished check stays there. When a review has expired, **Create the same plan again** makes a new
   one from the same values. Entra app registration is a reference
   item, because a missing permission pauses the installation later instead of blocking its start.
4. One stage list and a progress bar track real-time checkpoint and sub-phase progress from the
   customer executor, next to the live log. Each state of the installation has one screen with one
   next action: stop, continue from the stopped stage, or hand a command to an administrator and
   then check and continue. The guidance of the Hub names the button that the page shows.
5. Review required checkpoints. In default `continuous` mode, non-destructive checkpoints advance
   automatically once preparation is authorized, while any plan that deletes or replaces resources
   pauses for explicit confirmation. Before any Azure resource mutation occurs, `Reset setup` can
   clear the retained pre-apply configuration so the operator can select another region or target.
6. Wait for application initialization and independent verification. The UI shows ready and enables
   the verified HTTPS Console link only when the existing engine reports `deployment_ready=true`
   and the publication receipt digest matches.
7. The completion page then checks whether the new address opens from this computer. The Hub looks up
   the name, connects to TCP 443 and reads `/healthz`, and a hidden frame asks the same address in the
   browser, because a proxy or a Hub in WSL can use another path. When it opens, the guidance stays
   closed. Otherwise the page shows only what fits the blocked step: firewall and route, company DNS,
   HTTPS inspection, allowed addresses or browser settings, with the real address and IP. The operator
   can copy a request for the network team and check again. The check changes nothing, does not alter
   the readiness result, and accepts no other address from the request. An AKS installation without a
   Console address has nothing to check.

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
path; it cannot change the installation target, the artifact source or the outbound path, or switch
a public plan to a private profile. A changed plan requires its own current decision.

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
