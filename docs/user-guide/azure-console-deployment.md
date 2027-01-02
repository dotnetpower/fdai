---
title: Deploy FDAI Console to Azure
description: Compare five live-tested Azure hosting topologies for the Pure-Rust FDAI Management Console, deploy with Entra ID and Azure PostgreSQL, and avoid common subscription pitfalls.
---

# Deploy FDAI Console to Azure

You can deploy the Pure-Rust **FDAI Management Console** (`fdai-console-v1`) together with
`fdai-operator-service` and `fdai-core-control-plane` to Azure using Microsoft Entra ID sign-in,
Azure Database for PostgreSQL Flexible Server, and keyless Azure OpenAI chat. This guide compares
five live-tested Azure hosting topologies under identical workloads so you can choose the best
balance of latency, monthly cost, identity isolation, and operational overhead.

> **Deployment scope:** This guide covers streamlined 3-service Pure-Rust Console deployments on
> Azure using the 2x2 same-region matrix (`ACA` or `AKS` combined with `managed` or `self-hosted`
> PostgreSQL via `scripts/deployment/azure/deploy-console-azure.sh`) and hosting trade-offs. For
> private-network AKS installations, Release Hub image verification, or Lifecycle Hub-managed
> lifecycles, see [Deploy Quickstart](deploy-quickstart.md) and
> [Hub-managed lifecycle](../roadmap/deployment/hub-managed-lifecycle.md).

## What this guide covers

This reference explains the 3-service Pure-Rust Console architecture, compares five Azure hosting
options measured against the same database and Entra ID identity, provides copy-ready deployment
steps for Azure Container Apps (ACA) and Azure App Service Sidecars, and documents operational
findings that make fresh-subscription deployments succeed on the first attempt.

## Target architecture and identity boundaries

The Pure-Rust Console stack separates browser presentation, API orchestration, and cloud
observation into three distroless containers with minimum permissions (least privilege). Human
approval, also known as human-in-the-loop (HIL), and privileged execution identities remain
separate from the Console.

```mermaid
flowchart LR
  Browser["Operator Browser<br/>(Entra ID SSO)"] -->|HTTPS 443| Console["fdai-console-v1 :5290<br/>(External ingress / Easy Auth v2)"]
  Console -->|Internal HTTP +<br/>Entra JWT or HS256 assertion| Operator["fdai-operator-service :8010<br/>(Internal only)"]
  Operator -->|Internal HTTP| Core["fdai-core-control-plane :8014<br/>(Internal only)"]
  Console -->|Pooled TLS| PG[("Azure PostgreSQL<br/>Flexible Server (SSL)")]
  Operator -->|Pooled TLS| PG
  Core -->|Pooled TLS| PG
  Operator -->|Managed Identity<br/>(Keyless)| OpenAI["Azure OpenAI"]
  Core -->|Managed Identity<br/>(Reader)| ARM["Azure Resource Manager"]
```

| Service container | Port and exposure | Minimum-permission Managed Identity | Primary responsibility |
|-------------------|-------------------|-------------------------------------|------------------------|
| `fdai-console-v1` | `5290`, external HTTPS | `AcrPull` only | Serves Console UI and `/api/v1/*` routes, validates or bridges Easy Auth sessions, holds zero Azure mutation authority |
| `fdai-operator-service` | `8010`, internal HTTP only | `AcrPull`, `Cognitive Services OpenAI User` | Enforces Entra ID RS256 JWKS (and optional internal HS256 assertion) fail-closed auth, serves operational APIs, streams keyless Azure OpenAI chat |
| `fdai-core-control-plane` | `8014`, internal HTTP only | `AcrPull`, read-only roles at the management group or per subscription | Materializes repository rules, capabilities, workflows, ownership, and ontology catalogs on startup; runs read-only live Azure inventory observation |

## Compare the five Azure hosting topologies

All five topologies below were evaluated simultaneously with identical container images
(`fdai-console-v1`, `fdai-operator-service`, and `fdai-core-control-plane`), the same Entra ID v2
app registration, the same Azure PostgreSQL Flexible Server instance (populated with 8,570
operational rules, 60 capabilities, 16 workflows, 15-agent ownership records, and 820 live
observed Azure resources), and the same keyless Azure OpenAI deployment.

| Comparison dimension | 1. ACA 3-service (PG co-located) | 2. ACA 3-service (cross-region PG) | 3. App Service B1 Sidecars (`sitecontainers`) | 4. Azure VM + Docker + Caddy + `oauth2-proxy` | 5. ACI 3-container group |
|----------------------|----------------------------------|------------------------------------|-----------------------------------------------|-----------------------------------------------|--------------------------|
| Browser Entra ID SSO | Yes (Easy Auth v2 + HS256 bridge) | Yes (Easy Auth v2 + HS256 bridge) | Yes (Easy Auth v2 + built-in local TokenStore) | Yes (`oauth2-proxy` Entra OIDC) | Not built-in |
| Unauthenticated API guard | Fail-closed (`401`) | Fail-closed (`401`) | Fail-closed (`401`) | Fail-closed (`401`) | Fail-closed (`401` on backend) |
| Managed HTTPS / auto TLS | Yes (ACA Managed TLS) | Yes (ACA Managed TLS) | Yes (App Service Managed TLS) | Yes (Caddy Let's Encrypt TLS 1.3, HTTP/3) | No (plain HTTP without gateway) |
| DB round-trip (`db_latency_ms`) | **4 ms** | 147 ms | 142 ms | 40 ms | 147 ms |
| Multi-query dashboard (`/api/v1/overview/dashboard`) | **1,084 ms** | 2,842 ms | 3,465 ms | 1,745 ms | 3,070 ms |
| Cached rules (`/api/v1/governance/rules`, 8,570 rules) | 640 ms | **58 ms** | **85 ms** | 709 ms | **30 ms** |
| Core deliberations (`/api/v1/agents/deliberations`) | **631 ms** | 3,897 ms | 4,139 ms | 1,723 ms | 4,251 ms |
| Keyless Azure OpenAI chat (`POST /api/v1/chat/stream`) | Passed (`4.0 s`) | Passed (`3.2 s`) | Passed (`3.1 s`) | Passed (`4.1 s`) | Passed (`3.4 s`) |
| Estimated monthly compute cost (excluding DB) | ~45-75 USD (3 apps always-on; lower with scale-to-zero) | ~45-75 USD (3 apps always-on) | **~13 USD fixed** (single Linux B1 plan) | ~30-65 USD (SKU-dependent) | ~60-75 USD (2 vCPU / 3.5 GB always-on) |
| Operational effort | Low (fully managed, independent scaling) | Low (fully managed) | Low (single app, Always On, built-in TokenStore) | High (OS patching, Caddy, `oauth2-proxy`, NSG) | Medium (single YAML, needs separate HTTPS/SSO gateway) |

> **Latency trade-off note:** In the benchmark above, topologies 2, 3, and 5 ran in the operator's
> local region (~140 ms network round-trip from the PostgreSQL region), while topology 1 ran in
> the same region as PostgreSQL and topology 4 ran in a nearby region (~40 ms from PostgreSQL).
> When your subscription allows Azure PostgreSQL Flexible Server in the same region as your
> operators, placing compute and PostgreSQL together gives you both low client round-trip time
> and `2-4 ms` database latency.

## When to choose each topology

- **Production and multi-team operations (recommended):** Choose **ACA 3-service co-located with
  PostgreSQL**. Each service scales and updates independently, keeps a separate Managed Identity,
  exposes only `fdai-console-v1` to external HTTPS, and aligns with FDAI's least-privilege
  boundaries.
- **Small teams or lowest predictable cost:** Choose **App Service Linux B1 Sidecars
  (`sitecontainers`) co-located with PostgreSQL**. All three containers run on one fixed-cost B1
  instance (~13 USD/month), communicate over `127.0.0.1`, and use App Service's built-in local
  filesystem TokenStore (`/.auth/me` returns HTTP `200`) without requiring an external Storage
  Account.
- **Self-managed single host or HTTP/3 requirements:** Choose **Azure VM + Docker + Caddy +
  `oauth2-proxy`** only when your team prefers direct VM control and can manage OS security
  updates, virtual network subnet Network Security Groups (NSGs), and regional VM SKU quotas.
- **Short-lived internal smoke tests:** Choose **ACI 3-container group** for rapid, disposable
  checks. Avoid exposing ACI directly to public browsers because it lacks built-in HTTPS and
  Easy Auth.

## Choose a same-region deployment profile (2x2 matrix)

To eliminate cross-region database round-trip overhead (`2-4 ms` co-located vs `140+ ms`
cross-region), FDAI's streamlined Azure installer keeps compute and PostgreSQL in the **same
Azure region** and lets you choose both the runtime platform and the PostgreSQL hosting model:

| Runtime (`--runtime`) | Database (`--database`) | PostgreSQL implementation | Best suited for |
|-----------------------|-------------------------|---------------------------|-----------------|
| `aca` (same region) | `managed` (`postgres-flex`, default) | Azure Database for PostgreSQL Flexible Server (PG 16, SSL, automated backups and PITR) | Production ACA deployments where Managed PostgreSQL SKUs are available in your target region |
| `aca` (same region) | `self-hosted` (`postgres-aca`) | Internal TCP Container App (`ca-fdai-postgres:5432`, `pgvector/pgvector:pg16`, auto-provisioned VNet + Private Endpoint + Azure Files NFSv4.1 persistent mount by default; `--ephemeral-db` for disposable dev/test) | Regions where `Microsoft.DBforPostgreSQL` SKUs are restricted or private-only subscriptions enforcing `publicNetworkAccess: Disabled` and `allowSharedKeyAccess: false` |
| `aks` (same region) | `managed` (`postgres-flex`, default) | Azure Database for PostgreSQL Flexible Server (PG 16, SSL) + AKS Workload Identity deployments | Production Kubernetes teams standardizing on AKS with managed database operations |
| `aks` (same region) | `self-hosted` (`postgres-aks`) | In-cluster Kubernetes `StatefulSet` ([`deploy_rs/k8s-postgres-statefulset.yaml`](../../deploy_rs/k8s-postgres-statefulset.yaml), `pgvector/pgvector:pg16`, 32 GiB `managed-csi-premium` PVC, `ClusterIP` `fdai-postgres:5432`) | Any Azure region (including regions without Managed PostgreSQL SKUs) needing persistent Managed Disk storage and sub-2 ms cluster-local DB latency |

## Quick deployment with `deploy-console-azure.sh`

The repository ships a customer-agnostic, single-command deployment script at
[`scripts/deployment/azure/deploy-console-azure.sh`](../../scripts/deployment/azure/deploy-console-azure.sh)
that works on any fresh Azure subscription after `az login`.
[`scripts/deployment/azure/deploy-console-aca.sh`](../../scripts/deployment/azure/deploy-console-aca.sh)
remains available as a backwards-compatible wrapper for `--runtime aca`.

### Prerequisites

Confirm the following prerequisites before running the script:

- Azure CLI signed in to the target subscription (`az login`).
- Required permissions across three distinct domains (held by one full-admin account, or split across separate accounts via one-time CLI handoffs):
  - **Resource provisioning (Azure `Contributor` or `Owner`):** Create resource groups, Azure Container Registry (ACR), User-Assigned Managed Identities (UAMIs), your chosen runtime (`Microsoft.App` for ACA or `Microsoft.ContainerService` plus `kubectl` for AKS), and database (`Microsoft.DBforPostgreSQL` for `managed`).
  - **UAMI RBAC role assignment (Azure `Owner` or `User Access Administrator`):** Execute `Microsoft.Authorization/roleAssignments/write` (`az role assignment create`) to grant the UAMIs `AcrPull`, read access to their own Key Vault secrets, and read-only observation roles. To cover every subscription, including ones created later, hold this permission at the management group.
  - **Entra ID app registration (a person with Entra `Application Developer`, `Cloud Application Administrator`, `Application Administrator`, or `Global Administrator`):** Create the Entra App Registration and assign its `Owner` app role to the operator account. Managed identities need no Entra role. Without this right, the script installs everything else and prints the command for an Entra administrator.
- Optional: an Azure DNS zone if you want to bind a custom domain such as `console.example.com`.

> **Split-privilege note:** Entra ID directory roles do **not** grant Azure subscription RBAC write permission (`Microsoft.Authorization/roleAssignments/write`). If you deploy as a subscription `Contributor`, the printed `az role assignment create` handoff commands must be run by an Azure subscription **`Owner`** or **`User Access Administrator`** - not by an Entra ID-only administrator account.

### Run the deployment script

Preview any combination first with `--dry-run` (makes no Azure changes):

```bash
az login
az account show --query '{subscription:id,name:name}' --output table

# 1. ACA same-region + Managed PostgreSQL Flexible Server (default)
scripts/deployment/azure/deploy-console-azure.sh \
  --runtime aca --database managed \
  --resource-group <resource-group> --region <azure-region>

# 2. ACA same-region + Self-hosted PostgreSQL (internal TCP container)
scripts/deployment/azure/deploy-console-azure.sh \
  --runtime aca --database self-hosted \
  --resource-group <resource-group> --region <azure-region>

# 3. AKS same-region + Managed PostgreSQL Flexible Server
scripts/deployment/azure/deploy-console-azure.sh \
  --runtime aks --database managed \
  --resource-group <resource-group> --region <azure-region>

# 4. AKS same-region + Self-hosted PostgreSQL StatefulSet (Managed Disk PVC)
scripts/deployment/azure/deploy-console-azure.sh \
  --runtime aks --database self-hosted \
  --resource-group <resource-group> --region <azure-region>
```

To bind a custom domain with ACA Managed TLS, add the DNS options:

```bash
scripts/deployment/azure/deploy-console-azure.sh \
  --runtime aca --database managed \
  --resource-group <resource-group> --region <azure-region> \
  --custom-domain console.example.com \
  --dns-rg <dns-resource-group> \
  --dns-zone example.com
```

If you omit `--region`:

- With `--database managed`, the script queries your subscription's `Microsoft.DBforPostgreSQL`
  regional capabilities and selects the first available region so PostgreSQL Flexible Server and
  compute are always co-located.
- With `--database self-hosted`, no `Microsoft.DBforPostgreSQL` SKU is required, so you can
  deploy directly into any region that supports ACA or AKS.

Work that doesn't depend on other work runs at the same time, for example the private endpoints, the
storage, and the Container Apps environment. When one of these steps fails, the script runs it once more
in order, so you see the same error and administrator commands as before. To run everything in order, for
example to read the log of one step at a time, set `FDAI_PARALLEL_STEPS=0` before the command.

### What the script automates

1. Selects the target region so compute and PostgreSQL stay co-located, and creates the resource
   group and ACR (or reuses `--acr-name`).
2. Creates two separated Managed Identities: a Console/Operator identity (`AcrPull` plus optional
   `Cognitive Services OpenAI User` for keyless chat) and a Core Observer identity (`AcrPull` plus
   read-only roles). See [Observe every subscription](#observe-every-subscription).
3. Provisions PostgreSQL in the same region: either Azure PostgreSQL Flexible Server with SSL
   required (`--database managed`, or reuses `--pg-server`), an ACA internal TCP container
   (`--runtime aca --database self-hosted`), or the AKS `StatefulSet` in
   [`deploy_rs/k8s-postgres-statefulset.yaml`](../../deploy_rs/k8s-postgres-statefulset.yaml)
   (`--runtime aks --database self-hosted`), then applies all repository SQL migrations.
   A self-hosted database gets its own certificate, and FDAI connects with `sslmode=verify-full`.
   The certificate lasts about 10 years; running the script again replaces it when fewer than 90 days
   remain. FDAI images older than 0.5.18 can't verify this certificate.
   As its last step, the script makes a self-hosted database refuse connections without TLS and tests
   it. If a client still connects without TLS, the script names the client in a `WARNING` and leaves the
   database as it is. Update that client, then run the script again. The database doesn't restart for
   this step.
4. Creates a tenant-bound Entra ID v2 App Registration (`Owner`, `Approver`, `Contributor`, and
   `Reader` roles), assigns `Owner` to the signed-in operator, and generates a 32+ byte
   `FDAI_EASY_AUTH_ASSERTION_KEY` secret.
   Application secrets go to Azure Key Vault. See [Application secrets in Key Vault](#application-secrets-in-key-vault).
5. Builds the distroless images from [`deploy_rs/Dockerfile.distroless`](../../deploy_rs/Dockerfile.distroless)
   (skip with `--skip-build` when reusing prebuilt tags) and deploys `fdai-core-control-plane`,
   `fdai-operator-service`, and `fdai-console-v1` to ACA (with Easy Auth v2) or AKS (with Azure
   Workload Identity federated credentials).
6. With `--release-hub-url`, tells that Release Hub which version runs in which subscription. See
   [Report the installation to the Release Hub](#report-the-installation-to-the-release-hub).

### Report the installation to the Release Hub

An installation or update from a Release Hub ends with one report, so the Release Hub operator can see which
environments run which version. The report holds the subscription ID, version, region, whether it was an
installation or an update, and a hash that tells your environments apart. It doesn't hold the tenant, the
resource group name, or any account. The plan shows this before anything changes.

An update also sends the short status code of the installation, such as `H1-0.7.5-0-OK-7K`, when it asks for the
release list. The preview does the same, and the output shows the code. If the code can't be read, `UNREAD` or
`STOPPED` is sent and the update continues. A few minutes after the update, the code of the new version is sent the
same way.

To send nothing, add `--installation-report off`. The scripts store the choice in the resource group tag
`fdai-installation-report`, and later updates follow it. Use `--installation-report on` to change it back. If the
Release Hub can't be reached, the installation still succeeds. For the details, see
[See installed environments](../roadmap/deployment/hub-image-deployment.md#see-installed-environments).

### Application secrets in Key Vault

Every installation gets its own Azure Key Vault. It holds the database connection string, the
service tokens, the Entra ID client secret, the self-hosted PostgreSQL password, and the
installation credential. The apps keep only a reference:

- **Container Apps:** each app reads its secrets through a Key Vault reference with its own managed
  identity.
- **AKS:** the Azure Key Vault provider for Secrets Store CSI Driver mounts the secrets with
  Workload Identity. It also fills one Kubernetes Secret per app, named `fdai-kv-<app>`.
- **Least privilege:** each identity gets `Key Vault Secrets User` on the individual secrets that it
  needs, not on the vault. If your account cannot grant roles, the script stops and prints the
  commands for an administrator. Run it again afterwards.
- **Secrets entered in Settings:** one more secret, `fdai-settings-secrets`, holds them. The Console and
  the Operator API get `Key Vault Secrets Officer` on that one secret, so they can change it but no
  other secret. A rerun of the script never replaces what operators saved.
- **Private modes:** public access to the vault is disabled, and the apps use a Private Endpoint. With
  `--private-dns-mode existing`, the central DNS resource group also needs the zone
  `privatelink.vaultcore.azure.net`.

| Flag | Effect |
|------|--------|
| `--key-vault-name <name>` | Sets the vault name (3-24 characters, unique across Azure) |
| `--pe-kv-name`, `--pe-kv-psc-name`, `--dns-link-kv-name` | Set the names of the Private Endpoint, its connection, and the DNS link |
| `--key-vault-purge-protection` | Turns on purge protection. Azure can never turn it off again for that vault |

**Reinstall with the same name.** Azure keeps a deleted vault for 7 days. If you install again with the
same resource group, region, and vault name, the script recovers that vault and uses it. If the
deleted vault belongs to another resource group or region, the script stops and prints the
`az keyvault purge` command. The dry run reports this before anything changes. The script never purges a
vault itself, because that destroys the secrets.

Purge protection is off by default, because it would block the name until the 7 days end. The FDAI
rule `secret-store.purge-protection.enabled` therefore reports this vault. Turn it on for an
installation that you do not plan to recreate, or when your Azure Policy requires it.

**Installations without Key Vault** keep working, and an update leaves them as they are. To move the
secrets, run `deploy-console-azure.sh` again with the same options. The script removes the old
Kubernetes Secrets only after the apps run with the values from the vault.

### Change environment variables in Settings

An operator with the `Owner` role changes most service environment variables in **Settings** >
**Runtime environment**, without a deployment. The list shows each variable and the source of its
current value.

- **Order:** a value saved in the console wins over the deployment value. **Clear saved value** returns
  to the deployment value.
- **When it applies:** each row says whether a value applies within 30 seconds or after the service
  restarts.
- **Secrets:** you can enter a secret, but the console never shows it again. It goes to Key Vault, not
  to the database.
- **Lock a variable:** list its name in `FDAI_SETTINGS_LOCKED` (comma-separated) in the deployment. The
  console then shows the row but does not change it.
- **Local runs:** a saved value cannot turn on external sending or AI calls. It can turn them off.

Values that belong to the deployment itself, such as the database address and the sign-in settings,
stay read-only on this screen. The installer sets `FDAI_SETTINGS_KEY_VAULT_URI` and
`FDAI_SETTINGS_SECRET_DIR`. Without them the console refuses to save a secret. To add them to an older
installation, run `deploy-console-azure.sh` again with the same options.

Only one installation or update of a resource group can run at a time on one computer. A second run stops before it changes
anything and names the process that holds the lock. The lock doesn't cover other computers, so don't start an update from the
Hub while the script runs somewhere else.

### Observe every subscription

By default the script lets Core read all subscriptions, not only the one it is installed in. This sets
the most that FDAI can read. You choose what it monitors later, in
**Settings** > **Monitoring Scope** (the **Azure scope** card):

- **Management group first:** Core receives read-only roles at the tenant root management group, so
  subscriptions created later are observed without another deployment. To set a boundary, pass
  `--observe-management-group <id>`.
- **Per subscription otherwise:** If your account cannot grant roles at the management group, the
  script grants them on each subscription where it can. New subscriptions then need another run of
  the script or an update.
- **Missing permission never stops the deployment:** The script prints the commands an administrator
  can run. Until then, **Settings** > **Azure scope** lists those subscriptions as
  **Permission needed**.
- **Reader identities:** The script creates up to 20 user-assigned identities
  (`id-fdai-arg-reader-00` to `-19`, one per subscription) with `Reader` only. Azure Resource Graph
  limits queries per identity, so Core spreads its change detection across them.

**One Entra group for the reader identities (optional).** By default each reader identity has its own `Reader`
assignment. Choose a group in the setup wizard, or pass `--reader-group create` or
`--reader-group <object ID of a security group>`, to have one assignment for all of them at each scope.

- The group is only for the reader identities. FDAI gives it only `Reader`. Do not add an identity that can change
  resources, and do not use a group that already holds other roles.
- Creating a group or adding members needs an Entra right. If the group cannot be created, each identity gets its own
  assignment. If only the members cannot be added, the script prints the command for the owner of the group.
- Azure can take several hours to apply a new membership. Until then Core reads Azure with its own identity, and only
  the fast change detection of the reader identities is missing.
- Changing an existing installation to a group keeps the individual assignments. After Core reads with the group, an
  administrator can delete them. The choice is saved as the tag `fdai_reader_group` on the FDAI resource group, and
  updates keep it.

No write role is granted. To observe only the installation subscription, pass
`--observe-scope subscription`; to observe only its resource group, pass `--observe-scope rg`. Add
`--observe-rgs <name>,<name>` to that option to observe other resource groups of the subscription.
**Settings** > **Azure scope** then starts with exactly those resource groups, not with the whole
subscription.

To select several subscriptions, or resource groups in several subscriptions, choose
**Subscriptions and resource groups that I select** under **Scope to grant read access** in the setup
wizard. In the script, pass
`--observe-scope selected --observe-targets <subscription>,<subscription>/<resource group>`. You can
select up to 100 entries.

- Core gets its read roles only at the selected subscriptions and resource groups, and no reader
  identities are created. **Settings** > **Azure scope** starts with the same selection.
- If a role cannot be granted at one entry, the installation continues and prints the command for
  your administrator.
- An update does not widen this scope.

If FDAI is already installed on Azure Container Apps, the wizard and the script start from the scope
of that installation, so installing again never widens it by itself. On AKS the existing scope is not
read, so choose the same scope again. Roles that were already granted stay when you narrow the scope.
An administrator must remove the ones you no longer need.

In **Settings** > **Azure scope**, **Observe all subscriptions automatically** controls whether
subscriptions you did not select are included. A scope you saved yourself stays as it is until you
turn this option on.

### Prepare email through Microsoft 365

FDAI can send email in two ways. You choose one in **Settings** > **Integrations** after the
installation. The installer prepares both, and neither sends anything until you set it up.

**Sign in with the sender account** is the simple way. The installer creates an Outlook connection and
a Logic App, both named `logic-fdai-mail`, in the resource group. An Owner then signs in once with the
sender account from the mail card. The Logic App is billed per mail, and only the Console and Core can
call it. If outbound traffic is limited, allow `*.logic.azure.com`. To leave it out, pass
`--no-mail-logic-app` to the installer or `--skip-mail-logic-app` to the updater. Creating the
connection's role assignment needs the Owner role on the resource group. Without it, the installation
continues, and a later update by an Owner completes the setup.

**Microsoft Graph app** does not depend on a person's sign-in, but a Microsoft 365 administrator must
approve it. The installer creates one Microsoft Entra app registration named `fdai-mail-<resource-group>`. FDAI
uses it to send email when your Microsoft 365 is in a different tenant from Azure. The app has no
permission and no secret until a Microsoft 365 administrator approves it from **Settings** >
**Integrations**. Updates add both to an earlier installation and show them as `M365 Mail App` and
`Mail Logic App` in the plan. On Container Apps, one address, `/setup/mail-approval`, opens without a sign-in so that the
approval can return. It shows no data. Every other page still needs a sign-in.

If your account may not register apps, the installation continues and the mail card shows the commands.
To leave the app out, pass `--no-m365-mail-app` to the installer or `--skip-m365-mail-app` to the
updater. The app stays in your tenant when you delete the installation, so delete it in Microsoft Entra
if you no longer need it. See
[Report and alert email](../roadmap/interfaces/channels-and-notifications.md#72-report-and-alert-email-go-through-microsoft-365).

### Show the organization name and profile photo

The account menu shows the name, roles, organization name, and tenant ID of the signed-in user
without extra setup, on both Container Apps and AKS. These flags of `deploy-console-azure.sh` change
that:

| Flag | Effect | Permission |
|------|--------|------------|
| `--org-display-name <name>` | Sets the organization name yourself | None |
| `--no-account-org-name` | Hides the organization name and shows only the tenant ID | None |
| `--account-photo` | Shows the user's Microsoft profile photo instead of initials | Microsoft Graph application permission `ProfilePhoto.Read.All` on the Console managed identity |

The installer reads the organization name with your Azure sign-in and records it for the Console. A
managed identity may not receive the name from Azure. If the installer reports that no name was
returned, run it again with `--org-display-name`. To add the name to a Console installed earlier, run
the installer again; an update alone does not add it.

When you may not grant the Graph permission, the installation continues and prints the command for an
administrator. Until then, the menu shows initials. A new grant can take up to 24 hours to apply. Pass
`--account-photo` or `--no-account-org-name` again on every later run of the installer. Updates keep
the current settings. See [Console Account Menu](../roadmap/interfaces/console-account-menu.md).

### Receive data from a private AKS cluster

An observer in a private AKS cluster can send the cluster's resource list to FDAI. To let it reach FDAI
through the Console address:

1. Run `deploy-console-azure.sh` again with `--observer-relay on`. Later runs keep the choice. Pass
   `--observer-relay off` to close it. On Container Apps, this opens four fixed paths without a sign-in.
   Core accepts them only with a valid observer signature. On AKS, also pass `--custom-domain` with the
   host name of your HTTPS gateway in front of the Console, because the installer can't read it.
2. In the Console, open **Settings** > **Deployment · Onboarding** and find the cluster's card.
3. Expand **Observer enrollment · signing key**, check the observer ID, and select **Enroll observer**.
4. Copy the signing key. The Console shows it only once.
5. Run the two commands on the card where `kubectl` reaches the cluster.

The card shows **Last received** when the first data arrives, usually within a minute. To replace a lost
or leaked key, select **Issue a new key** and run the commands again. To stop an observer, select
**Revoke enrollment**.

The card's deployment plan uses the installed Core image, which also holds the observer. The cluster's
kubelet identity needs the `AcrPull` role on the installation's registry, and the cluster's nodes must
reach that registry.

To skip the relay on AKS, put your own HTTPS gateway in front of Core. In the plan's manifests, replace
the Console address with the gateway's address in the `--gateway-origin` argument and in the network
policy. Core accepts only the Operator and the Console until you admit the gateway's Pods, for example:

```yaml
apiVersion: networking.k8s.io/v1
kind: NetworkPolicy
metadata:
  name: observer-gateway-to-core
  namespace: fdai
spec:
  podSelector:
    matchLabels:
      app: fdai-core-control-plane
  policyTypes: [Ingress]
  ingress:
    - from:
        - namespaceSelector:
            matchLabels:
              kubernetes.io/metadata.name: <gateway-namespace>
          podSelector:
            matchLabels:
              app: <gateway-app>
      ports:
        - protocol: TCP
          port: 8014
```

Pass on only the paths under `/v1/connector/`. When a private CA signed the gateway's certificate, add
the CA certificate to the observer's Secret as `FDAI_GATEWAY_CA_PEM`.

An installation from an earlier release needs one more run of `deploy-console-azure.sh`, because an
update alone does not create the signing key. See
[Signed delivery to Core](../roadmap/architecture/aks-outbound-connector.md#signed-delivery-to-core).

## Alternative: App Service Linux B1 Sidecars

When you want a single fixed-cost deployment (~13 USD/month compute) with native Easy Auth
TokenStore support, deploy the three distroless containers onto one Linux B1 App Service using the
Azure App Service `sitecontainers` API:

1. Create a Linux `B1` App Service Plan and Web App in the same region as your Azure PostgreSQL
   Flexible Server, assign a User-Assigned Managed Identity (`AcrPull` and `Cognitive Services
   OpenAI User`), and set `alwaysOn: true`.
2. Configure shared App Settings once on the Web App (`FDAI_DATABASE_URL`,
   `FDAI_OPERATOR_URL=http://127.0.0.1:8010`, `FDAI_CORE_URL=http://127.0.0.1:8014`,
   `FDAI_CONSOLE_V1_TRUST_EASY_AUTH=1`, `FDAI_EASY_AUTH_ASSERTION_KEY`, Entra tenant/audience, and
   keyless Azure OpenAI endpoint/deployment). All sidecar containers inherit these settings.
3. Register three sitecontainers through the ARM `sitecontainers` endpoint:
   - `main` (`isMain: true`, `targetPort: 5290`, `fdai-console-v1`)
   - `operator` (`isMain: false`, `targetPort: 8010`, `fdai-operator-service`)
   - `core` (`isMain: false`, `targetPort: 8014`, `fdai-core-control-plane`)
4. Enable App Service Authentication (`authsettingsV2`) with Microsoft Entra ID, set
   `login.tokenStore.enabled: true` (App Service uses its built-in local filesystem token store and
   does not require a public Storage Account), and register
   `https://<your-hostname>/.auth/login/aad/callback` on your Entra ID App Registration. To turn on
   logs from the Console, also register `https://<your-hostname>/setup/logs` as a single-page
   application redirect URI. The deployment script registers both.

## Permissions of the FDAI identities

An installation finishes even when the installer may not give every permission. What is missing is
listed in the Console under **Settings > Users & IAM > Deployment accounts**, and an Owner sees a
notice. Each entry says what does not work, which role on which scope is missing, and who can give it.

- **Give or take back.** An Owner of the Console signs in to Azure in a separate window, checks the
  change, and confirms it. Azure decides with the permissions of that person: Owner, User Access
  Administrator, or Role Based Access Control Administrator on the scope. The identity of the Console
  has no right to change permissions.
- **Limits.** The Console offers only the roles that the installer uses, never Owner, Contributor, or a
  role that can give permissions. It takes back a permission only from an identity of the FDAI design,
  after it compared account, role, and scope with Azure.
- **Older installations.** An installation that left no list is compared with the design of FDAI. A
  permission gets a button only when the inventory shows its exact scope. Otherwise the entry asks you
  to run the update again. A role on Key Vault counts as missing only for a secret that an app reads
  from there, so an installation without a Key Vault needs none.
- **Secrets on AKS.** Azure does not show which secret an app on AKS reads. The installer and the update
  give the Console the names of these secrets for each identity, never a value. Until the next update,
  an older installation on AKS is compared only by role.
- **Update agent.** An older agent still holds Contributor on the FDAI resource group. The Console
  offers the four narrow roles first and allows Contributor to be removed only when all four exist.
- **Without the sign-in window.** Every entry has a command that you can send to another administrator.
  The Console cannot change an Entra group, so membership of the reader group is always a command.
- **Record.** The audit log keeps who changed which permission. Nothing changes in Azure when the start
  of the change cannot be recorded.

The tables on the screen come from the last inventory, so they follow a change after the next reading.

## Architecture and operational lessons learned

### Co-locate compute with PostgreSQL and use connection pooling

Every unpooled TLS PostgreSQL connection across regions adds a full TCP plus TLS handshake per
query (over 1,300 ms across trans-oceanic regions). The Pure-Rust PostgreSQL adapter
(`crates/adapters/fdai-adapter-postgres`) maintains a bounded per-DSN idle connection pool (up to
12 idle connections, 60-second TTL, automatic single reconnect on stale sockets). Pooling drops
cross-region latency by nearly 10x (to ~145 ms), and co-locating compute in the same region as
PostgreSQL lowers single-query latency to `2-4 ms`.

### Handle enterprise Storage Account policies with Easy Auth v2

Enterprise Azure Policy assignments often enforce `publicNetworkAccess=Disabled` and
`allowSharedKeyAccess=false` on new Storage Accounts. On ACA, this prevents mounting an external
Blob TokenStore for Easy Auth v2, so ACA forwards `x-ms-client-principal` (with
`auth_typ: "AuthenticationTypes.Federation"`) and `x-ms-client-principal-idp: aad` without an
`x-ms-token-aad-access-token` header.

To keep browser sign-in working without weakening fail-closed API protection:

- `fdai-console-v1` supports an opt-in Easy Auth bridge (`FDAI_CONSOLE_V1_TRUST_EASY_AUTH=1`) that
  parses the verified Entra principal header and mints a short-lived (60-second) HMAC-SHA256
  internal assertion JWT signed with `FDAI_EASY_AUTH_ASSERTION_KEY` (minimum 32 bytes).
- `fdai-operator-service` validates both standard Entra ID RS256 JWKS bearer tokens and the
  internal HS256 assertion only when `FDAI_EASY_AUTH_ASSERTION_KEY` is configured. By default,
  both features are disabled and requests fail closed with HTTP `401`.
- On App Service Linux, the built-in local filesystem TokenStore works independently of external
  Storage Account policies, so `/.auth/me` returns HTTP `200` and token refresh works out of the
  box.

### Configure keyless Azure OpenAI across all compute types

`crates/adapters/fdai-adapter-cloud` automatically detects the Azure compute identity surface:

- **ACA and App Service:** uses `IDENTITY_ENDPOINT` and `X-IDENTITY-HEADER` (passing
  `AZURE_CLIENT_ID` when a User-Assigned Managed Identity is attached).
- **Azure VM and ACI:** uses Azure Instance Metadata Service (IMDS) at `169.254.169.254`.

Assign the `Cognitive Services OpenAI User` role on your Azure OpenAI resource to the Console,
Operator, and Core Managed Identities, and set `AZURE_OPENAI_ENDPOINT`,
`AZURE_OPENAI_DEPLOYMENT_NAME`, and `AZURE_OPENAI_API_VERSION`. No API keys are stored in
environment variables or secrets.

`deploy-console-azure.sh` does this automatically. It uses an Azure OpenAI account in the target
subscription that has a chat model. If there is none, it creates an account and one chat model:

- The model is one that the region offers and that has free quota. You pay for the tokens you use.
- The deployment type is Global Standard. If it has no free quota, the script tries Data Zone
  Standard and then Standard. With the first two, Azure can process requests outside the installation
  region. If your data must stay in the region, use `--ai-model existing` with your own account.
- API keys are turned off. In a private network mode, public access is off too, and the account gets
  a Private Endpoint and the `privatelink.openai.azure.com` zone.
- The new account has a tag (`fdai:component=ai-model`) and is in the FDAI resource group. Another
  installation in the same subscription doesn't use it.
- The Console identity gets the `Cognitive Services OpenAI Contributor` role on this account only, so
  an Owner can create another model in the Console settings. It gets no such role on an account that
  existed before.

To never create an account, set `--ai-model existing`, or select **Use an existing model only** in
the setup wizard. `--ai-account-name` sets the account name.

If the script can't create or connect a model, for example because no quota is free, the installation
still completes and prints a `WARNING` with the cause next to the final `READY` line. Until Azure
OpenAI is connected, chat returns only a fixed status message. After you fix the cause, rerun the
script or run an update. Both also create a model for an older installation that has none. The setup
wizard shows the cause on its completion page.

To use an account in another subscription, set `AZURE_OPENAI_ENDPOINT` (and optionally
`AZURE_OPENAI_DEPLOYMENT_NAME`) before you run the script. The script finds the account across the
subscriptions you can read and verifies or grants the role for all three identities. If a role is
missing and you can't grant it, the installation stops with the commands for an Azure RBAC admin.

When you rerun the script on an existing installation, it keeps the Azure OpenAI settings of the
installed apps unless you set `AZURE_OPENAI_ENDPOINT`. If the settings changed, the apps are updated
even when their images are already current. If the script can't read the installed settings, it stops
instead of overwriting them.

### Automatic catalog materialization and single-writer inventory

On startup, `fdai-core-control-plane` automatically runs catalog materialization (also available
manually via `--materialize-catalogs`) to populate PostgreSQL with:

- All repository operational rules (active and collected catalogs) and governance frameworks
  (WARA, MCSB, CAF, WAF).
- The 60-entry canonical capability catalog from
  [`config/capability-catalog.json`](../../config/capability-catalog.json).
- All 16 workflow definitions (in both `state_kv` and `workflow_definition`), 15-agent ownership
  records, and ontology metamodel types.

Core compares the shipped catalogs with the stored ones on every start and writes them again when
they differ, so an update also refreshes an existing database. The startup log shows
`CATALOG_BOOTSTRAP_CURRENT` (nothing to do), `CATALOG_BOOTSTRAP_OK` (written), or
`CATALOG_BOOTSTRAP_INCOMPLETE` with the parts that failed. After a failure, Core retries three times
and then again on the next start.

If you run multiple Console test environments against one shared PostgreSQL database, keep
`FDAI_AZURE_INVENTORY_OBSERVER_ENABLED=1` on a single primary Core instance and set
`FDAI_AZURE_INVENTORY_OBSERVER_ENABLED=0` on secondary Core instances so live Azure inventory
writes do not contend.

### Parity with AKS, Release Hub, and Lifecycle Hub

The Kubernetes deployment manifests
([`deploy_rs/k8s-console-v1-deployment.yaml`](../../deploy_rs/k8s-console-v1-deployment.yaml) and
[`deploy_rs/k8s-core-deployment.yaml`](../../deploy_rs/k8s-core-deployment.yaml)) and the unified
distroless Dockerfile ([`deploy_rs/Dockerfile.distroless`](../../deploy_rs/Dockerfile.distroless))
use the same environment variable contracts and startup catalog bootstrap. Deployments
orchestrated through AKS, Release Hub, or Lifecycle Hub inherit the same data completeness and chat
behavior without bespoke scripts.

The Console checks sign-in only when `FDAI_ENTRA_TENANT_ID` and `FDAI_API_AUDIENCE` both have a
value. Without them, everyone who can reach the Console can read its data. The deployment script and
the wizard set both. If you apply the Console manifest yourself with `kubectl`, its pod doesn't start
until you create the ConfigMap that holds them:

```bash
kubectl create configmap fdai-console-sign-in \
  --from-literal=FDAI_ENTRA_TENANT_ID=<tenant-id> \
  --from-literal=FDAI_API_AUDIENCE=api://<app-id>
```

Kubernetes checks that the two keys exist, not that they have a value. An empty value starts the
Console without a sign-in check.

## Update an existing deployment from `hub.msfdai.com`

After deploying the FDAI Management Console through Lifecycle Hub or `deploy-console-azure.sh`,
you can update the running ACA or AKS workloads directly to the latest published, non-recalled
release on `https://hub.msfdai.com` without re-specifying initial infrastructure options:

```bash
# 1. Preview the latest RELEASE version and image digest diff (zero Azure changes)
scripts/deployment/azure/update-console-azure.sh \
  --resource-group <resource-group> \
  --dry-run

# 2. Apply full 3-service update (core -> operator -> console-v1) with DB migrator
scripts/deployment/azure/update-console-azure.sh \
  --resource-group <resource-group> \
  --yes

# 3. Single-component update (for example, Console Web only)
scripts/deployment/azure/update-console-azure.sh \
  --resource-group <resource-group> \
  --only console-v1 \
  --yes

# 4. Direct anonymous pull without importing into a customer ACR
scripts/deployment/azure/update-console-azure.sh \
  --resource-group <resource-group> \
  --direct-pull \
  --yes
```

If you only have the standalone `fdai-hub` binary installed (no local repository checkout), run
the embedded equivalent directly:

```bash
fdai-hub update-console --resource-group <resource-group> --dry-run
fdai-hub update-console --resource-group <resource-group> --yes
```

Key safety behaviors built into [`scripts/deployment/azure/update-console-azure.sh`](../../scripts/deployment/azure/update-console-azure.sh):

- Discovers existing ACA Container Apps or AKS Deployments, target ACR, and current images from
  the resource group without mutating VNet, Entra ID app, or secret definitions, except
  for the repairs that the plan lists.
- Creates missing reader identities and read-only role assignments so Core can observe every
  subscription (see [Observe every subscription](#observe-every-subscription)). `--dry-run` shows
  this as `Observer Access`. An installation deployed with `--observe-scope rg` or an explicit
  `--observe-scope subscription` is not widened. Skip the step with `--skip-observer-access`.
- Reports whether Core collects data for mandatory monitoring, and never changes that setting by
  itself. The plan shows it as `Monitoring`. To turn it on, pass `--enable-mandatory-monitoring`.
- Stops when the AKS cluster is stopped, and prints the `az aks start` command for it.
- Reports the version to the Release Hub at the end, also when everything is already current. Turn it off with
  `--installation-report off`. See
  [Report the installation to the Release Hub](#report-the-installation-to-the-release-hub).
- Checks that each app configured for Azure OpenAI holds a role that allows keyless access to that
  account. The plan lists missing `Cognitive Services OpenAI User` roles, and they are granted after
  you approve it, even if the images are already current. If you can't grant roles, the update
  continues and prints the command for an Azure RBAC admin. Use `--skip-openai-access` to skip this
  check.
- Checks that the AI model exists. The plan shows the result as `AI model`. If no app has a model, or
  the model that FDAI created was deleted, the update connects or creates one after you approve the
  plan. It never changes an existing model or an account that you chose. If a model can't be created,
  for example because a policy forbids it or no quota is free, the update still completes and prints
  the cause and what to do. If Azure gives no answer, the update stops waiting after 2 minutes for a
  check and after 10 minutes for the creation, and then continues. Use `--ai-model existing` to never create a model, or `--skip-ai-model` to skip this check. An
  installation that used `--ai-model existing` keeps that choice in a resource group tag.
- Selects the latest published, non-recalled SemVer release on `https://hub.msfdai.com`
  (`--channel RELEASE` by default, or pin `--version <semver>`). Optional Ed25519 signature
  verification activates automatically whenever `--hub-public-key <path-or-b64>` or
  `FDAI_CUSTOMER_RELEASE_PUBLIC_KEY_B64` is supplied.
- Imports digest-pinned images (`@sha256:...`) via cross-tenant anonymous pull into your ACR,
  or pulls directly with `--direct-pull`. Azure copies the images server-side, so a registry without
  public network access stays private. That registry must allow trusted Azure services, which the
  installer sets.
- Runs the release-matched `fdai-pg-migrator` job before rolling out workloads (opt out with
  `--skip-migrations`), blocks accidental downgrades unless `--allow-rollback` is passed, warns
  and stops when Lifecycle Agent is active unless `--override-lifecycle-agent` is passed, and
  automatically rolls back updated components if readback or live `/healthz` + `/readyz` checks
  fail.

### Update through the Lifecycle Agent

An installation with a Lifecycle Agent gets its updates from a Lifecycle Hub. On Container Apps the agent does
these steps for an approved release:

1. It checks and copies all images of the release.
2. It migrates the database with the `fdai-pg-migrator` image of the release, in the temporary job
   `caj-fdai-update-migrate`. If the migration fails twice, the agent changes no app, reports the failure to the
   Hub, and keeps the job, so that you can read its log.
3. It updates Core, the Operator API, and the Console, and checks their health. If a check fails, it restores the
   previous images.
4. It reports the result to the Hub, and then updates itself.

On AKS the agent can't migrate the database yet. It refuses a release that contains a migration, and reports this
to the Hub. Use `update-console-azure.sh --override-lifecycle-agent` there instead.

Agents up to release 0.6.99 don't start in a Container Apps installation with a private network. If the log shows
`health_url must use https:// or loopback`, update once to a later release with
`update-console-azure.sh --override-lifecycle-agent`. After that, the agent updates itself.

For a correct alert, Core has to know the account of the agent. The agent reads the secrets of the Core app before
a database migration, and Core reports such a read of an unknown account. If only the agent updates an older
installation, this alert stays. Install one newer release with `update-console-azure.sh --override-lifecycle-agent`
to note the account. The script notes it together with the new Core version, so it changes nothing when the
installation already runs that release. An installation made with a current release has the note already.

### Check the signature of a release image

The release workflow signs each release image with [Cosign](https://docs.sigstore.dev/cosign/) before it publishes
the release. Release 0.6.94 is the first one with image signatures. Earlier releases have none, and are installed
without this check.

- **Check:** The installer and the updater check who signed the images before they copy or start one. They stop,
  and change nothing, when an image has no signature from the FDAI release workflow. The check is part of
  `fdai-hub`, so you don't install Cosign. Without `fdai-hub`, they show a warning and continue.
- **Copy:** They copy the signatures into your registry with the images, so that a scan of your registry finds
  them. When a signature can't be copied, they show a warning and continue.
- **Database image:** An installation with its own PostgreSQL copies `fdai-pgvector` by a fixed digest, and copies
  its signature. An update copies the signature for an earlier installation. If there is no signature, they show a
  note and continue, because the digest already names the exact image.
- **Network:** The machine that runs `fdai-hub` reads the signatures over HTTPS from
  `crfdairh2610release.azurecr.io` and `crfdairh2610release.koreacentral.data.azurecr.io`. If it can't reach them,
  it tries again with `curl`, which uses the proxy and the certificates of the machine, and then reads the
  signatures through the Release Hub. It checks them the same way in each case. When nothing answers, the installation
  or update logs a warning with the address and the reason, and goes on: the release names the digest of each image, so
  Azure copies exactly those images. It still refuses an image whose signature is missing or not valid.
- **Lifecycle Agent:** The agent does the same check and copy before an update. The signed upgrade plan already
  names each image by its digest. For this reason, an agent that can't reach these addresses writes a warning to
  its log and continues, but it refuses a missing or wrong signature.
- **Exceptions:** `FDAI_ALLOW_UNSIGNED_IMAGES=1` accepts images without a valid signature. If you publish your
  own releases, set `FDAI_IMAGE_SIGNER_IDENTITY` to the address of your release workflow instead.

To check an image yourself, install Cosign and use the `image_ref` that the release manifest names:

```bash
cosign verify \
  --certificate-identity https://github.com/dotnetpower/fdai/.github/workflows/release-hub-publish.yml@refs/heads/main \
  --certificate-oidc-issuer https://token.actions.githubusercontent.com \
  <image_ref>
```

The command fails when the image has no signature from the FDAI release workflow.

The database image `fdai-pgvector` has a signature from the same workflow. The Hub images `fdai-release-hub` and
`fdai-lifecycle-hub` come from another workflow, so use `hub-image-publish.yml` in place of
`release-hub-publish.yml` for them. Hub images that were built by hand have no signature.

## Start, restart and mandatory monitoring by deployment path

FDAI starts with its host on Azure. Whether [mandatory monitoring](../roadmap/rules-and-detection/mandatory-security-monitoring.md)
collects data on a schedule depends on how you deployed or updated it:

| Deployment path | Start and restart | Mandatory monitoring |
|---|---|---|
| `deploy-console-azure.sh` on ACA | ACA starts the apps and replaces failed replicas | On. Turn it off with `--no-mandatory-monitoring` |
| `deploy-console-azure.sh` on AKS | Kubernetes starts the apps and replaces failed pods. After `az aks stop`, nothing runs until you start the cluster | On. Turn it off with `--no-mandatory-monitoring` |
| Terraform (`infra/`) | Same as the hosting service | Off. Set `enable_mandatory_35_monitoring = true` and `enable_monitoring = true` |
| `update-console-azure.sh` | Replaces the apps one at a time. Stops if the AKS cluster is stopped | Unchanged. Turn it on with `--enable-mandatory-monitoring` |
| Local (`make console-v1-up` and similar) | You start the services | Off, unless you set `FDAI_MANDATORY_SCHEDULER_ENABLED=true` for Core |

- **Terraform default:** the baseline stays off because its alert rules are billable and count against
  the subscription's alert quota. While it is off, the `mandatory_35_monitoring_readiness_warnings`
  output in the plan starts with `BLOCKER [all]`.
- **Opt-out:** an installation with `FDAI_MANDATORY_MONITORING_ENABLED=false` stays off after an update.
  Only `--enable-mandatory-monitoring` turns it on again. The option works when the images are already
  current. If Core does not become ready with the new setting, the updater restores the previous one.

### Turn on the logs that monitoring needs

Open **Operating Rules > Mandatory monitoring** in the Console. **Set these up first** lists what is
missing. You see the exact change before anything is applied, and **Undo** deletes only the settings
that FDAI made.

| Setting | Needed role | Cost |
|---|---|---|
| Sign-in and admin logs | Security Administrator in Microsoft Entra ID, and Log Analytics Contributor on the workspace | Log Analytics storage. Sign-in logs need Entra ID P1, risk logs P2 |
| App, Key Vault and AI service logs | Monitoring Contributor on the subscription, and Log Analytics Contributor on the workspace | Log Analytics storage |
| Normal work | Owner in the Console | None |

The administrator signs in to Microsoft in a separate window. The sign-in stays in that window, and
FDAI records only who changed what. An older installation has no redirect URI for that window. On
Container Apps, an update adds it and keeps the existing addresses. If the update isn't allowed to
change the Entra app, it continues and shows a command for an Entra administrator.

To start a stopped AKS cluster:

```bash
az aks start --resource-group <resource-group> --name <cluster-name>
```

## Verify a live deployment

Run the following checks against your deployed Console URL (`https://console.example.com`):

```bash
CONSOLE_URL="https://console.example.com"

# 1. Confirm Console readiness, PostgreSQL reachability, and internal Operator connectivity
curl -fsS "${CONSOLE_URL}/readyz"

# 2. Confirm fail-closed authentication (expect HTTP 401 without a token)
curl -s -o /dev/null -w "%{http_code}\n" "${CONSOLE_URL}/api/v1/overview/dashboard"

# 3. Acquire an Entra v2 access token for your registered API scope and verify live APIs
TOKEN="$(az account get-access-token --scope "api://<app-client-id>/access" --query accessToken -o tsv)"
curl -fsS -H "Authorization: Bearer ${TOKEN}" "${CONSOLE_URL}/api/v1/overview/dashboard"
curl -fsS -H "Authorization: Bearer ${TOKEN}" "${CONSOLE_URL}/api/v1/governance/rules?limit=5"
curl -fsS -H "Authorization: Bearer ${TOKEN}" "${CONSOLE_URL}/api/v1/agents/capabilities"
curl -fsS -H "Authorization: Bearer ${TOKEN}" "${CONSOLE_URL}/api/v1/chat/health"
```

Then open `${CONSOLE_URL}` in your browser, sign in with Microsoft Entra ID, confirm the live data
source banner shows `operator-service+postgres` with zero HTTP `401` errors, and send a test
question in the Command Deck chat panel.

## Troubleshoot common deployment issues

| Symptom | Likely cause | Recommended action |
|---------|--------------|--------------------|
| Browser signs in to Entra ID, then Console shows HTTP `401` | ACA Easy Auth TokenStore is disabled (no `x-ms-token-aad-access-token` forwarded) or assertion key mismatch | Enable `FDAI_CONSOLE_V1_TRUST_EASY_AUTH=1` on `console-v1` and set the identical 32+ byte `FDAI_EASY_AUTH_ASSERTION_KEY` on both `console-v1` and `operator-service`, or use App Service local TokenStore |
| Dashboard takes >2.5 seconds while `/rules` is fast | Compute is deployed in a different Azure region from PostgreSQL Flexible Server | Co-locate ACA or App Service in the same region as PostgreSQL Flexible Server |
| PostgreSQL or VM deployment fails with `SkuNotAvailable` or `NotAvailableForSubscription` | Target region restricts the requested PostgreSQL or VM SKU in your subscription | Omit `--region` in `deploy-console-aca.sh` to auto-select an available PostgreSQL region, or check regional SKU capabilities with `az rest` before provisioning |
| Storage Account creation fails or blocks Easy Auth Blob TokenStore | Subscription Azure Policy enforces `publicNetworkAccess=Disabled` or `allowSharedKeyAccess=false` | Keep ACA TokenStore disabled with the HS256 assertion bridge, or use App Service Linux with its built-in local filesystem TokenStore |
| VM custom domain times out on ports 80/443 | A subnet-level NSG blocks inbound `80` and `443` even when the NIC NSG allows them | Check both NIC and subnet NSGs on the VM's virtual network and add explicit inbound `80`/`443` rules |
| A database client reports `no pg_hba.conf entry ... no encryption` | The self-hosted database refuses connections without TLS | Connect with `sslmode=verify-full` and the CA certificate from the ConfigMap or Container Apps secret `fdai-postgres-ca` |
| Fresh database shows partial rules or empty capabilities/workflows | `fdai-core-control-plane` has not run startup catalog materialization against the database | Confirm `ca-fdai-core` is connected to the same `FDAI_DATABASE_URL` and check startup logs for catalog materialization, or run `fdai-core-control-plane --materialize-catalogs` once |
| Chat panel reports unconfigured LLM or `403` | Missing `Cognitive Services OpenAI User` role or missing `AZURE_CLIENT_ID` on UAMI | Grant `Cognitive Services OpenAI User` on the Azure OpenAI resource to the Operator Managed Identity and verify `AZURE_CLIENT_ID`, `AZURE_OPENAI_ENDPOINT`, and `AZURE_OPENAI_DEPLOYMENT_NAME` |
| `az role assignment create` handoff fails with `AuthorizationFailed` (`Microsoft.Authorization/roleAssignments/write`) | Commands were run with a `Contributor` account or an Entra ID-only admin account (such as `Cloud Application Administrator` with only `Reader` on the subscription) | Sign in as an Azure subscription `Owner` or `User Access Administrator` to run the `az role assignment create` handoff commands, then click **Verify handoff** and **Resume** in `/setup` |

## Next steps

| To learn about | Read |
|----------------|------|
| Full private-network and Release Hub Azure deployment | [Deploy Quickstart](deploy-quickstart.md) |
| Local Pure-Rust Console and 9-service development | [Local Development Quickstart](local-development-quickstart.md) |
| Entra ID app registration and RBAC App Roles | [Entra App Registration](../runbooks/entra-app-registration.md) |
| Signed Release Hub image bootstrap | [Release Hub Image Deployment](../roadmap/deployment/hub-image-deployment.md) |
| Hub-managed lifecycle architecture | [Hub-Managed Lifecycle](../roadmap/deployment/hub-managed-lifecycle.md) |
