---
title: Lifecycle Hub Get Started
description: Install and run FDAI Lifecycle Hub on a local PC, an Azure Linux VM via SSH or Bastion tunnel, or as an always-on Azure service.
---

# Lifecycle Hub Get Started

FDAI Lifecycle Hub (`fdai-hub`) is the Pure-Rust installer and fleet lifecycle manager for FDAI. Use it in two ways: as an on-demand **Bootstrap launcher** to deploy FDAI Console into Azure with pre-creation resource name verification, or as an **always-on Hub service** to manage signed channel upgrades and drift across multiple installations.

> **After first install:** Once FDAI Console is deployed and verified ready in Azure, it runs 24/7 on its own. If you only needed initial deployment, you can safely stop your local or jumpbox `fdai-hub` process.

## Choose your starting environment

| Environment | Where `fdai-hub` runs | Access & Azure sign-in | Best fit |
|-------------|-----------------------|------------------------|----------|
| **1. Local PC / WSL2** | Operator workstation (`127.0.0.1:8021`) | Local browser (`http://127.0.0.1:8021/setup`) + interactive `az login` | Fastest initial setup and PoC when your workstation can reach Azure APIs |
| **2. Azure Linux VM (Jumpbox / Private VNet)** | Linux VM inside customer VNet (`127.0.0.1:8021`) | SSH port forwarding (`ssh -L 127.0.0.1:8021:127.0.0.1:8021`) or Azure Bastion tunnel + `az login --use-device-code` (or VM Managed Identity) | Restricted corporate networks, Private VNet / Private Endpoint access, zero public ports on VM |
| **3. Always-on Azure Hub** | Azure Container Apps / AKS (`infra/lifecycle-hub`) or dedicated Linux VM (`systemd` + HTTPS proxy) | Entra ID authentication (`operator_auth`) over corporate HTTPS domain | Ongoing multi-installation channel upgrades, rollbacks, and drift governance |

## Prerequisites

Install these tools on the machine where `fdai-hub` runs (Linux x86-64/ARM64, macOS, or Windows WSL2):

- **Required for all Azure deployments:** `bash`, `az` (Azure CLI), `jq`, `openssl`
- **Required for AKS deployments:** `kubectl`
- **Required only when running from source (`git clone`):** `git`, Rust stable (`cargo`), `make`
- **Not required to run:** Python and Node.js are not needed (the prebuilt UI bundle is embedded in `fdai-hub` and committed under `lifecycle_rs/hub/ui/dist`).

### Required Azure and Entra ID permissions (split-privilege handoff)

Deploying through `/setup` touches three separate permission domains. One account with all three can complete setup without pauses, or you can split responsibilities across accounts using one-time CLI handoffs:

| Permission domain | Required role | Scope | Used for |
|-------------------|---------------|-------|----------|
| **1. Resource provisioning** | Azure `Contributor` or `Owner` | Target subscription | Creating resource groups, VNet, ACR, ACA/AKS, PostgreSQL, Storage, and Managed Identities |
| **2. Managed Identity RBAC delegation** | Azure `Owner` or `User Access Administrator` | Target subscription and ACR | Running `az role assignment create` (`Microsoft.Authorization/roleAssignments/write`) to grant UAMIs `AcrPull`, `Reader`, and optional observability roles |
| **3. Entra ID app registration** | Entra `Cloud Application Administrator`, `Application Administrator`, or `Global Administrator` | Microsoft Entra tenant | Creating the Entra app registration (`az ad app create`), redirect URI, and App Roles |

> **Do not mix Entra ID and Azure RBAC handoffs:** An Entra ID-only administrator (for example `Cloud Application Administrator` or `User Administrator`) does **not** hold Azure subscription `Microsoft.Authorization/roleAssignments/write` permission, and a pure `Contributor` cannot assign RBAC roles either. When `/setup` pauses at an **Azure RBAC handoff (`az role assignment create`)**, run those commands as an Azure subscription **`Owner`** or **`User Access Administrator`** - not with the Entra-only admin account.

### Required Azure Resource Providers (pre-registration)

Azure deployments and live FDAI observation rely on two groups of Azure Resource Providers on the target subscription. When the signed-in account lacks subscription-level registration permission (for example, a resource-group-scoped `Contributor`), have a subscription `Contributor` or `Owner` pre-register them before setup:

**1. Core deployment Resource Providers (11 providers)** — required to provision FDAI Console / Always-on Lifecycle Hub infrastructure:

| Resource Provider | Used for |
|-------------------|----------|
| `Microsoft.App` | Azure Container Apps environments and apps |
| `Microsoft.ContainerRegistry` | Private Azure Container Registry (ACR) |
| `Microsoft.ContainerService` | Azure Kubernetes Service (AKS) clusters |
| `Microsoft.DBforPostgreSQL` | Managed PostgreSQL Flexible Server |
| `Microsoft.ManagedIdentity` | Workload User-Assigned Managed Identities (UAMIs) |
| `Microsoft.Network` | Virtual Networks, subnets, Private Endpoints, Private DNS |
| `Microsoft.OperationalInsights` | Log Analytics workspace for container logs |
| `Microsoft.Storage` | Azure Storage accounts and Azure Files durable state |
| `Microsoft.KeyVault` | Azure Key Vault secrets and managed keys |
| `Microsoft.CognitiveServices` | Azure OpenAI / AI service integration |
| `Microsoft.Authorization` | Azure RBAC role assignments and policy inspection |

**2. Runtime discovery & posture Resource Providers (7 providers)** — required for FDAI live inventory, security, cost, and compliance observation:

| Resource Provider | Used for |
|-------------------|----------|
| `Microsoft.ResourceGraph` | Resource inventory and topology discovery |
| `Microsoft.PolicyInsights` | Azure Policy compliance posture |
| `Microsoft.Security` | Microsoft Defender for Cloud security posture |
| `Microsoft.CostManagement` | Cost Management and FinOps queries |
| `Microsoft.ResourceHealth` | Azure Resource Health status observation |
| `Microsoft.RecoveryServices` | Recovery Services backup and vault posture |
| `Microsoft.Insights` | Activity Log, metrics, diagnostic settings, and alerts |

Register both sets of providers and check their registration state with Azure CLI:

```bash
# Optional: select the target subscription first
# az account set --subscription "<SUBSCRIPTION_ID>"

DEPLOYMENT_PROVIDERS=(
  Microsoft.App
  Microsoft.ContainerRegistry
  Microsoft.ContainerService
  Microsoft.DBforPostgreSQL
  Microsoft.ManagedIdentity
  Microsoft.Network
  Microsoft.OperationalInsights
  Microsoft.Storage
  Microsoft.KeyVault
  Microsoft.CognitiveServices
  Microsoft.Authorization
)

DISCOVERY_PROVIDERS=(
  Microsoft.ResourceGraph
  Microsoft.PolicyInsights
  Microsoft.Security
  Microsoft.CostManagement
  Microsoft.ResourceHealth
  Microsoft.RecoveryServices
  Microsoft.Insights
)

for rp in "${DEPLOYMENT_PROVIDERS[@]}" "${DISCOVERY_PROVIDERS[@]}"; do
  az provider register --namespace "$rp"
done

# Check registration status (may take 1-2 minutes until all show Registered)
for rp in "${DEPLOYMENT_PROVIDERS[@]}" "${DISCOVERY_PROVIDERS[@]}"; do
  printf '%-32s %s\n' "$rp" "$(az provider show --namespace "$rp" --query registrationState -o tsv)"
done
```

### Optional: install prerequisites on a clean Linux VM

If you are starting from a fresh Ubuntu/Debian or RHEL/Rocky/Alma Linux VM without Azure CLI (`az`) or `jq`:

```bash
# Ubuntu / Debian: base tools + Azure CLI
sudo apt-get update && sudo apt-get install -y curl jq openssl ca-certificates git
curl -sL https://aka.ms/InstallAzureCLIDeb | sudo bash

# RHEL / Rocky / AlmaLinux: base tools + Azure CLI
# sudo dnf install -y curl jq openssl ca-certificates git
# sudo rpm --import https://packages.microsoft.com/keys/microsoft.asc
# sudo dnf install -y https://packages.microsoft.com/config/rhel/9/packages-microsoft-prod.rpm
# sudo dnf install -y azure-cli

# Optional (only if deploying AKS): install kubectl via Azure CLI
sudo az aks install-cli

# Optional (only if running Path B from source checkout): install Rust stable + make
# sudo apt-get install -y build-essential pkg-config libssl-dev
# curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y
# source "$HOME/.cargo/env"
```

Verify the installed tools:

```bash
az version && jq --version && openssl version
```

## Option 1: Start on a local PC or WSL2

### Path A - Release Hub one-line binary install (no Rust toolchain needed)

```bash
# 1. Install the fdai-hub single binary
curl -fsSL https://hub.msfdai.com/install | sh -s -- --tool fdai-hub --dir "$HOME/.local/bin"
export PATH="$HOME/.local/bin:$PATH"

# 2. Sign in to Azure
az login

# 3. Start Lifecycle Hub (safe dry-run mode by default)
fdai-hub start --lang en --region koreacentral

# Or enable live Azure deployment from the Setup Wizard:
FDAI_BOOTSTRAP_EXECUTE=1 fdai-hub start --lang en --region koreacentral
```

> **Note on standalone binary scope:** `fdai-hub` embeds both the UI and `deploy-console-azure.sh` for prebuilt ACA deployments. If you deploy **AKS** (which applies `deploy_rs/k8s-*.yaml`) or run local SQL migrations from `migrations/`, use **Path B (source checkout)** until those manifests are bundled into the release archive.

### Path B - Run directly from the repository (latest `main`)

```bash
# 1. Clone the repository
git clone https://github.com/dotnetpower/fdai.git
cd fdai

# 2. Sign in to Azure
az login

# 3. Start Lifecycle Hub
# Safe dry-run verification mode (0 Azure changes):
make lifecycle-hub-up

# Live Azure deployment mode (adds "Deploy to Azure now" in Step 3):
FDAI_BOOTSTRAP_EXECUTE=1 FDAI_BOOTSTRAP_REGION=koreacentral FDAI_BOOTSTRAP_LANG=en make lifecycle-hub-up
```

Open **`http://127.0.0.1:8021`** (Deploy Center) or **`http://127.0.0.1:8021/setup`** (Setup Wizard) in your browser.

## Option 2: Start on an Azure Linux VM (Jumpbox / Private VNet)

Keep `fdai-hub` bound strictly to loopback (`127.0.0.1:8021`) on the VM. Do **not** expose port `8021` on a public IP or NSG rule. The `/setup` API enforces loopback Origin and CSRF boundaries by default.

### Optional: create a new Azure Linux VM and connect over SSH

If you do not already have a Linux jumpbox VM, you can provision an Ubuntu 24.04 VM and restrict SSH (port `22`) to your current public IP:

```bash
RG="rg-fdai-vm-test"
LOCATION="koreacentral"        # Other region examples: westus3, eastus2, japaneast
VM_NAME="vm-fdai-jumpbox"
ADMIN_USER="azureuser"
VM_SIZE="Standard_B2s"         # If SkuNotAvailable occurs in a region, try Standard_D2ds_v7 or Standard_D2s_v3

# 1. Create the resource group
az group create --name "$RG" --location "$LOCATION" -o none

# 2. Create an Ubuntu 24.04 LTS Linux VM (generates SSH keys if needed)
VM_IP=$(az vm create \
  --resource-group "$RG" \
  --name "$VM_NAME" \
  --location "$LOCATION" \
  --image Ubuntu2404 \
  --size "$VM_SIZE" \
  --admin-username "$ADMIN_USER" \
  --generate-ssh-keys \
  --public-ip-sku Standard \
  --query publicIpAddress -o tsv)

# 3. Restrict SSH (22) inbound access to your current public IP only
MY_IP=$(curl -s https://ifconfig.me)
az network nsg rule update \
  --resource-group "$RG" \
  --nsg-name "${VM_NAME}NSG" \
  --name default-allow-ssh \
  --source-address-prefixes "${MY_IP}/32" \
  -o none

echo "VM_IP=$VM_IP"
```

Connect to the VM terminal while forwarding port `8021` for the local browser in one session:

```bash
# Terminal session + IPv4 loopback 8021 port forwarding together:
ssh -L 127.0.0.1:8021:127.0.0.1:8021 "${ADMIN_USER}@${VM_IP}"

# Or terminal session only:
# ssh "${ADMIN_USER}@${VM_IP}"
```

> **Tip:** The jumpbox VM does not have to be in the same region as your FDAI target deployment (for example, you can run the VM in `westus3` or `eastus2` while deploying FDAI to `koreacentral`). When you finish testing, delete the temporary VM resource group with `az group delete --name "$RG" --yes --no-wait`.

### 1. Install `fdai-hub` or clone the repository on the Linux VM

On a fresh Linux VM, install the base tools (`az`, `jq`, `openssl`, `git`) - plus Rust stable and `make` if using Path B - from [Optional: install prerequisites on a clean Linux VM](#optional-install-prerequisites-on-a-clean-linux-vm) first, then pick either Path A or Path B:

```bash
# Path A - Release Hub single binary install (no Rust toolchain needed):
curl -fsSL https://hub.msfdai.com/install | sh -s -- --tool fdai-hub --dir "$HOME/.local/bin"
export PATH="$HOME/.local/bin:$PATH"

# Path B - Clone the repository (latest main; requires Rust stable + make):
# git clone https://github.com/dotnetpower/fdai.git
# cd fdai
```

### 2. Sign in to Azure and start `fdai-hub` on the Linux VM

```bash
# On the Azure Linux VM: authenticate without a local browser
az login --use-device-code
# (Or if the VM has a Managed Identity with target subscription permissions:)
# az login --identity

# Path A (installed single binary, loopback only):
FDAI_BOOTSTRAP_EXECUTE=1 fdai-hub start --host 127.0.0.1 --port 8021 --lang en --region koreacentral

# Path B (inside the cloned fdai directory, loopback only):
# FDAI_BOOTSTRAP_EXECUTE=1 FDAI_BOOTSTRAP_REGION=koreacentral FDAI_BOOTSTRAP_LANG=en make lifecycle-hub-up
```

### 3. Tunnel port `8021` from your operator PC

If you already connected using `ssh -L 127.0.0.1:8021:127.0.0.1:8021` above, skip opening a second tunnel and go straight to `http://127.0.0.1:8021/setup`. Otherwise, run one of the following on your operator PC:

```bash
# Direct SSH port forwarding (explicit 127.0.0.1 avoids IPv6-only [::1] binding on WSL2/Linux):
ssh -N -L 127.0.0.1:8021:127.0.0.1:8021 <vm-user>@<vm-host-or-ip>

# Or via Azure Bastion (zero public IP on the VM):
az network bastion tunnel \
  --name <bastion-name> \
  --resource-group <bastion-rg> \
  --target-resource-id <vm-resource-id> \
  --resource-port 8021 \
  --port 8021
```

Then open **`http://127.0.0.1:8021/setup`** in your local browser. Because the browser connects to `127.0.0.1:8021`, all CSRF and same-origin protections work without opening inbound VM ports. In Step 1 of the wizard, expand **Sign-in options** and check **Use device code sign-in** if you need to re-authenticate from a headless VM.

## Option 3: Run Lifecycle Hub as an always-on Azure service

When you manage multiple FDAI installations over time (signed channel upgrades, rollbacks, and drift checks), deploy Lifecycle Hub itself as a managed service rather than a temporary local tool:

- **Guided Setup Wizard deployment (fastest, recommended):** Open **`/setup`** using Option 1 or Option 2, select **Always-on Lifecycle Hub (ACA)** in Step 2, choose durable state storage (**Azure Files durable state** or **Managed PostgreSQL Flexible Server**), and deploy. Supports **2-phase Contributor + Entra Admin handoff** (FDAI Management Console deployments as a pure `Contributor` additionally pause for a one-time **Azure Subscription `Owner` or `User Access Administrator`** RBAC handoff):
  1. **Phase 1 (Azure Contributor, zero Entra permissions needed):** Leave Entra fields blank to deploy the Container App safely in fail-closed remote standby and obtain its exact HTTPS URL.
  2. **Phase 2 (Entra Operator Auth handoff):** In Step 4, copy the generated **SPA Redirect URI** or **Entra Admin CLI** snippet for your Entra administrator, then enter the returned Tenant ID and App Client ID and click **Bind Entra Operator Auth** (or run `scripts/deployment/azure/deploy-lifecycle-hub-azure.sh --bind-entra-only`).
- **Enterprise Terraform IaC deployment:** Use the Terraform root in [infra/lifecycle-hub/README.md](../../infra/lifecycle-hub/README.md) when organizational standards require reviewed Terraform state, custom domains, or signed TUF catalog adoption policies.
- **Dedicated customer Linux VM (`systemd`):** Run `fdai-hub` under `systemd` bound to `127.0.0.1:8021` behind an internal HTTPS reverse proxy (Nginx or Caddy) with remote Entra ID operator authentication configured via `FDAI_ENTRA_TENANT_ID`, `FDAI_HUB_REMOTE_ORIGIN` (or `FDAI_LIFECYCLE_HUB_REMOTE_ORIGIN`), `FDAI_HUB_SPA_CLIENT_ID` (or `FDAI_API_AUDIENCE`), `FDAI_HUB_OPERATOR_SCOPE`, and `FDAI_HUB_OPERATOR_IDS`.

## Walkthrough: 4-step Setup Wizard (`/setup`)

1. **Step 1 - Connect Azure:** Click **Refresh active subscription** (or **Sign in to Azure**) to bind the active Azure CLI subscription.
2. **Step 2 - Choose target & naming convention:**
   - Choose what to deploy: **FDAI Management Console** (ACA or AKS) or **Always-on Lifecycle Hub (ACA)**.
   - Select runtime (**ACA** or **AKS**) and same-region database (**Self-hosted PostgreSQL 16** / **Azure Files durable state** or **Managed PostgreSQL Flexible Server**).
   - For Console deployments, pick **CAF Default**, **Org Standard**, or **Custom Template** in the **Organization (Prefix) & Resource Naming** card and verify every planned Azure resource name before creation. For Always-on Lifecycle Hub deployments, optionally expand **Always-on Hub options** to customize the Container App name, container image, or inline Entra ID operator auth.
3. **Step 3 - Review & apply:** Inspect the locked resource-name manifest and plan digest. Run a **Dry-run verification** first (0 Azure changes) — if Azure Policy conflicts (required tags, allowed tag values, allowed regions, or Public Network Access restrictions) are detected, adjust them inline and re-run dry-run without resetting. Then switch to **Deploy to Azure now** when `FDAI_BOOTSTRAP_EXECUTE=1` is enabled.
4. **Step 4 - Ready:** Copy or open the verified HTTPS destination (FDAI Console or Always-on Lifecycle Hub). For an Always-on Lifecycle Hub deployed without inline Entra auth, complete **Phase 2: Entra Operator Auth Handoff** directly from this screen.

> **Important (`Private Backends` & Jumpbox VM):** In Step 2, leave **Console HTTPS allowlist CIDRs** empty unless strict IP allowlisting is required (Console is already protected by Microsoft Entra ID Easy Auth). If you enter CIDRs, supply your **operator browser / corporate NAT public IP** (e.g. `203.0.113.10/32`) — never enter the Azure Jumpbox VM IP or a private VNet CIDR (`10.x`, `172.16-31.x`, `192.168.x`), or browsers outside that allowlist will see HTTP 403 `RBAC: access denied`.

## Troubleshooting

### Console shows `RBAC: access denied` (HTTP 403) right after install

In Azure Container Apps, `RBAC: access denied` is returned by the **Envoy ingress IP filter** (`ipSecurityRestrictions`), **not** by Entra ID or Azure RBAC. This occurs when `Console HTTPS allowlist CIDRs` was configured with an IP (such as a Jumpbox VM IP) that differs from your browser's public egress IP:

```bash
# 1. Inspect current IP access restrictions on the Console Container App
az containerapp ingress access-restriction list -g <resource-group> -n <console-app-name> -o table

# 2. Option A (Recommended when Entra ID Easy Auth is sufficient): remove the IP restriction
az containerapp ingress access-restriction remove -g <resource-group> -n <console-app-name> --rule-name allow-cidr-1

# 3. Option B (Keep IP allowlisting): add your browser/office public IP (check https://ifconfig.me from your browser)
az containerapp ingress access-restriction set -g <resource-group> -n <console-app-name> \
  --rule-name allow-office --ip-address "<browser-public-ip>/32" --action Allow
```

## Updating an already-deployed Console from `hub.msfdai.com`

Once Lifecycle Hub has deployed the FDAI Management Console (ACA or AKS), you can update it
directly from the CLI to the latest published, non-recalled release on `https://hub.msfdai.com`
using either the standalone `fdai-hub` binary or the repository script:

```bash
# Dry-run: inspect current vs latest hub.msfdai.com release (0 Azure changes)
fdai-hub update-console --resource-group <resource-group> --dry-run

# Apply full stack update (fdai-pg-migrator + core -> operator -> console-v1)
fdai-hub update-console --resource-group <resource-group> --yes

# Update only a single component (e.g., console-v1) or pull anonymously without customer ACR import
fdai-hub update-console --resource-group <resource-group> --only console-v1 --yes
fdai-hub update-console --resource-group <resource-group> --direct-pull --yes
```

In a repository checkout, `scripts/deployment/azure/update-console-azure.sh` accepts the exact
same flags. When you later want strict Ed25519 catalog signature verification, pass
`--hub-public-key <path-or-b64>` (or export `FDAI_CUSTOMER_RELEASE_PUBLIC_KEY_B64`).

## Common options & environment variables

| Variable or flag | Default | Purpose |
|------------------|---------|---------|
| `FDAI_BOOTSTRAP_EXECUTE=1` | unset (dry-run only) | Enables the **Deploy to Azure now** live execution option in Step 3. |
| `--region` / `FDAI_BOOTSTRAP_REGION` | `koreacentral` | Default Azure region (for example `koreacentral`, `eastus2`). |
| `--lang` / `FDAI_BOOTSTRAP_LANG` | `en` | Initial UI language (`en` or `ko`). |
| `--runtime` / `FDAI_BOOTSTRAP_RUNTIME` | `aca` | Initial compute runtime (`aca` or `aks`). |
| `--release-hub` / `FDAI_RELEASE_HUB_URL` | `https://hub.msfdai.com` | Signed Release Hub origin URL. |
| `--host` / `--port` | `127.0.0.1` / `8021` | Local HTTP bind host and port. |

## Next steps

| To learn about | Read |
|----------------|------|
| Full Azure deployment options (CLI, source, offline) | [Deploy Quickstart](deploy-quickstart.md) |
| Always-on Lifecycle Hub Terraform deployment | [infra/lifecycle-hub/README.md](../../infra/lifecycle-hub/README.md) |
| Lifecycle Hub crate & local development reference | [lifecycle_rs/hub/README.md](../../lifecycle_rs/hub/README.md) |
| Local fullstack development (Console + Hubs + DB) | [Local Development Quickstart](local-development-quickstart.md) |
| FDAI product overview and operating model | [FDAI Get Started](get-started.md) |
