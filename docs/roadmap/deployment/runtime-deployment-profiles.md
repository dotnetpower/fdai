---
title: Runtime Deployment Profiles
---
# Runtime Deployment Profiles

FDAI runs on Azure Container Apps (ACA) or on Azure Kubernetes Service (AKS). This document compares the two, says what
the installer creates, and names the parts of the older design that aren't built.

> **Deployment distribution:** The [constitution](../architecture/fdai-constitution.md#article-1-purpose-and-scope)
> defines three installation paths: the one-command source deployment, the signed offline package, and the
> [Hub-managed lifecycle](hub-managed-lifecycle.md). The signed offline package can't be installed with the current
> commands.

> **Current state (checked 2026-12-27):** both runtimes work with one script,
> `scripts/deployment/azure/deploy-console-azure.sh`. `fdai-up.sh`, `fdaictl provision azure`, and the
> [Lifecycle Hub](../../user-guide/lifecycle-hub-get-started.md) all use it. The coordinator that made a Terraform plan
> for each step, a managed host with claims and receipts, node and cost calculations, product add-ons, and an offline
> kit was Python and is gone. Its design is in [the version before the Rust correction](https://github.com/dotnetpower/fdai/blob/236701bc117adc5858dcdcfc376e782ce4c2abbe/docs/roadmap/deployment/runtime-deployment-profiles.md). To install, use
> the [Deploy quickstart](../../user-guide/deploy-quickstart.md).

## Design at a glance

You choose a runtime and a database when you install. They always run in the same region.

| Choice | Values | Default |
|--------|--------|---------|
| `--runtime` | `aca` (also `container-apps`), `aks` | `aca` |
| `--database` | `managed` (also `postgres-flex`), `self-hosted` (also `postgres-aca`, `postgres-aks`) | `managed` |
| `--network-mode` | `public`, `private-backends`, `full-private` | `public` |
| `--edition` | see [editions](../../user-guide/deploy-quickstart.md#edition-and-trial) | `lite-observe-alert` |

All combinations run the same container images, apply the same database migrations, and give the same rights. The runtime
never changes what FDAI may do in Azure. Changing the runtime of an existing installation isn't supported; install FDAI
again instead.

**Not built:** an approval profile for one operator, a product profile with add-ons, and a signing key for policy
administration. No service reads `FDAI_APPROVAL_PROFILE_JSON`.

## Operator contract

```bash
scripts/deployment/azure/fdai-up.sh --hub-public-key <trusted-public.pem> \
  --region <region> --runtime aks --database managed --dry-run
```

`--dry-run` prints the plan and all names and changes nothing. In a terminal, the script asks once before it creates
resources. After an interruption, run the same command again: it reads the real state, skips what is complete, and
repairs the rest. There is no separate approval for each step.

### AKS browser access

The Console is a normal service in the cluster. By default it has only an address inside the cluster. An installation can
use a load balancer (`--aks-service-type LoadBalancer`), but the script refuses one that would show the Console without
encryption, unless you allow it. For a private installation, open the Console from a machine in the network. The
AKS path creates no API Management and no Static Web App.

The Operator service and Core are never open to the internet. A network rule in the cluster lets only the Console and the
Operator service reach Core, and only the Console reach the Operator service.

### Defaults and validation

| Setting | Default |
|---------|---------|
| Nodes | 3 (`--aks-node-count`); the system parts of AKS already need about 2.5 virtual processors |
| Node size | The first usual size that your subscription can use in the region (`--aks-vm-size` to choose) |
| Namespace | `fdai` |
| Console and Operator service on AKS | 2 copies each; Core has 1 |
| Managed database | PostgreSQL 16; the script picks a size that your subscription offers |

FDAI doesn't calculate whether all containers fit on the nodes, and it doesn't read prices before the installation.

## State ownership

The installer keeps no Terraform state. Azure is the source of truth: each run reads the resources again. Some facts, such
as the digest of the applied database migrations, are kept as tags. The script refuses to change a setting that can't be
changed in place, and says so (`FDAI_IMMUTABLE_DRIFT`).

FDAI reads the resources of your subscriptions with the inventory observer in Core, on both runtimes. The limits and the
way back after an error are in
[Continuous Operational Instance Graph](../architecture/continuous-operational-instance-graph.md). The setting
`FDAI_ONTOLOGY_TYPED_SELECTION_SHADOW` and its configuration file no longer exist.

The Terraform roots in `infra/` are for contributors. The installer doesn't use `infra/runtimes/aks`.

## Runtime rendering

- **ACA:** one container app for each service, with health checks. Only the Console can be open to the internet.
- **AKS:** the script fills in the files `deploy_rs/k8s-*.yaml` and applies them with `kubectl`. It adds a rule that keeps
  at least one Console and one Operator service during maintenance, and scales each of them between 2 and 4 copies.
- On AKS, containers don't run as root, have a read-only file system, and drop all Linux capabilities.

**More services.** `scripts/deployment/azure/expand-enterprise-topology.sh` adds the isolated executor and the canary to an
existing installation. For the largest edition it also adds the cost collector and document processing with a virus scanner.
[Operating and Verification](../operations/operating-and-verification.md) describes the canary.
The executor comes from the signed release that `--image-tag` names, and Azure copies it into the registry of the
installation. Pass the version that the installation runs.

**Not built:** the evidence verifier as a part of the installer, a certification of the private network, and jobs for
catalog reviews and for the archive.

## Identity and secrets

Each service has its own managed identity. On AKS, each service account is linked to one identity, so a container gets
only the rights of its service. The identity of Core reads Azure; by default it can read every subscription of the
tenant's root management group. The executor has its own identity. It gets no right to change anything until an Owner
gives it a role on a scope with `--approve-executor-rbac --executor-scope`.

Secrets are in Key Vault. The containers get them through the Key Vault add-on of AKS or through secret references of
ACA. People sign in with Microsoft Entra ID
([User RBAC and Identity](../interfaces/user-rbac-and-identity.md)).

### Executor role on the Hub path

`infra/runtimes/aks/workloads` has a variable `hub_managed` for a cluster that the lifecycle agent manages. The installer
doesn't use this root. See [Hub-managed lifecycle](hub-managed-lifecycle.md).

### Exact external Deployment scaling

The variable `executor_external_scale_targets` in the same root gives the executor the right to scale named
deployments in other namespaces. **Not built in Rust:** the isolated executor changes Azure resources only and has no
Kubernetes client.

### Attached-identity Kubernetes authentication

**Not built.** The Python executor could sign in to a Kubernetes API with its managed identity. The Terraform module of
the executor still accepts `kubernetes_direct_api` and sets `FDAI_KUBERNETES_DIRECT_API_JSON`, but no Rust service reads
it. Don't give the executor rights in a cluster for this purpose.

### Cluster security baseline

The script creates the cluster with these settings:

- network rules between containers (Cilium), and Azure Policy for the cluster;
- the Key Vault add-on, and Container Insights when a Log Analytics workspace exists;
- workload identity, and automatic updates of the node image;
- with `--network-mode full-private`, a private API address. Outbound traffic goes through a route table to your firewall
  or through a NAT gateway (`--egress-mode`).

Microsoft Entra sign-in for the cluster without local accounts is off by default. Turn it on with
`FDAI_AKS_DISABLE_LOCAL_ACCOUNTS=1`.

### Detailed private-network provisioning

Choose the network when you install. **Not built:** a page in the Console that changes a public installation into a
private one. The steps and roles for a private network are in
[Deploy FDAI Console to Azure](../../user-guide/azure-console-deployment.md).

## PostgreSQL profiles

- **Managed:** Azure Database for PostgreSQL Flexible Server. Azure makes backups and can restore a point in time. Use it
  for production.
- **Self-hosted:** one PostgreSQL container with `pgvector` and a persistent disk, in the cluster or in ACA. Connections
  need TLS with a checked certificate. It has one copy and no high availability. You are responsible for the backup
  ([In-cluster PostgreSQL operations](../../runbooks/in-cluster-postgres-operations.md)).

`scripts/deployment/azure/migrate-db-to-managed.sh` moves a self-hosted database to a managed server.

## Provisioning graph

The script runs these stages in order and reports each one as done, skipped, or repaired: register the resource
providers, import or build the images, create identities and roles, create the database, register the application in
Microsoft Entra ID, create the runtime, apply the migrations, and start and check the services.

**Not built:** a claim before each change, a residual plan, and a second plan without changes as proof.

## Deployment payloads

With the Release Hub, the script imports signed images by their digest. With `--source .` it builds them with Docker. The
machine needs the tools from the
[quickstart](../../user-guide/deploy-quickstart.md#prerequisites) and access to the internet.

## Completion evidence

The run ends with a line that starts with `[deploy-console-azure] READY`. It means that the services answered their checks.
It doesn't prove that a backup can be restored or that the installation survives the loss of a zone. Test both yourself
before you use FDAI in production.

## Related docs

| To learn about | Read |
|----------------|------|
| Implementation progress | [Runtime deployment profile implementation](../../roadmap-implementation/deployment/runtime-deployment-profiles.md) |
| Standalone command and web-guided setup | [Installable Deployment CLI](installable-deployment-cli.md), [Lifecycle Hub Bootstrap](lifecycle-hub-bootstrap.md) |
| Concrete Azure inventory | [Deploy and Onboard](deploy-and-onboard.md) |
| Production gates | [Production deployment hardening](production-deployment-hardening.md) |
| Runtime portability | [CSP-Neutrality Contracts](../architecture/csp-neutrality.md) |
