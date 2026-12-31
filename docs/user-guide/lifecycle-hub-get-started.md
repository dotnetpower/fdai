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
| **1. Resource provisioning** | Azure `Contributor` or `Owner` | Target subscription | Creating resource groups, VNet, ACR, ACA/AKS, PostgreSQL, Storage, Key Vault, and Managed Identities |
| **2. Managed Identity RBAC delegation** | Azure `Owner` or `User Access Administrator` | Target subscription, ACR and Key Vault. Also the management group, to observe every subscription | Running `az role assignment create` (`Microsoft.Authorization/roleAssignments/write`) to grant UAMIs `AcrPull`, `Key Vault Secrets User` on their own secrets, `Reader`, and optional observability roles |
| **3. Entra ID app registration** | A person with Entra `Application Developer`, `Cloud Application Administrator`, `Application Administrator`, or `Global Administrator` | Microsoft Entra tenant | Creating the Entra app registration (`az ad app create`), redirect URI, and App Roles |

> **Do not mix Entra ID and Azure RBAC handoffs:** An Entra ID-only administrator (for example `Cloud Application Administrator` or `User Administrator`) does **not** hold Azure subscription `Microsoft.Authorization/roleAssignments/write` permission, and a pure `Contributor` cannot assign RBAC roles either. When `/setup` pauses at an **Azure RBAC handoff (`az role assignment create`)**, run those commands as an Azure subscription **`Owner`** or **`User Access Administrator`** - not with the Entra-only admin account.

**The managed identities need no Entra role.** The third row is only for the person who registers the sign-in app. FDAI never gives a managed identity `Cloud Application Administrator` or another Entra directory role. What to do depends on how you sign in:

| Sign-in in Step 1 | Console sign-in app |
|-------------------|---------------------|
| A person who may register apps | The installation creates the app. Nothing else to do. |
| A person who may not register apps | The installation finishes without the app. Step 4 shows one command for an Entra administrator. Until it has run, nobody can sign in to Console. |
| Managed identity of the VM | The same as the row above. Do not give the identity an Entra role. |

Rights that are missing do not stop the installation when Console can start without them. Step 2 lists before the start what works with your account, what an administrator has to help with, and a request text to copy. After the installation, Console and the installation log list what is still open.

**When a policy blocks `az login`:** Do not work around the policy. Three ways stay inside it: install from an Azure VM with its managed identity, run Lifecycle Hub on a computer where the organization allows Azure CLI sign-in, or ask the administrator for an exception. The administrator can see in the Entra sign-in logs which policy refused the sign-in.

### Required Azure Resource Providers (pre-registration)

Azure deployments and live FDAI observation rely on two groups of Azure Resource Providers on the target subscription. When the signed-in account lacks subscription-level registration permission (for example, a resource-group-scoped `Contributor`), have a subscription `Contributor` or `Owner` pre-register them before setup:

**1. Core deployment Resource Providers (11 providers)** - required to provision FDAI Console / Always-on Lifecycle Hub infrastructure:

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

**2. Runtime discovery & posture Resource Providers (7 providers)** - required for FDAI live inventory, security, cost, and compliance observation:

| Resource Provider | Used for |
|-------------------|----------|
| `Microsoft.ResourceGraph` | Resource inventory and topology discovery |
| `Microsoft.PolicyInsights` | Azure Policy compliance posture |
| `Microsoft.Security` | Microsoft Defender for Cloud security posture |
| `Microsoft.CostManagement` | Cost Management and FinOps queries |
| `Microsoft.ResourceHealth` | Azure Resource Health status observation |
| `Microsoft.RecoveryServices` | Recovery Services backup and vault posture |
| `Microsoft.Insights` | Activity Log, metrics, diagnostic settings, alerts, and the Application Insights resource (installation continues without it) |

Choose the target subscription. Paste a whole block at once. When a numbered menu appears, type the number and press Enter.

```bash
{
  IFS=$'\n'
  echo "Target subscription:"
  select TARGET_SUBSCRIPTION in $(az account list --query "[?state=='Enabled'].name" -o tsv); do [ -n "$TARGET_SUBSCRIPTION" ] && break; done
  az account set --subscription "$TARGET_SUBSCRIPTION"
  unset IFS
}
```

Register both sets of providers and check their registration state with Azure CLI:

```bash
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

> **Note on standalone binary scope:** `fdai-hub` embeds the UI, the deployment scripts, the AKS manifests and the SQL migrations, so it can deploy both ACA and AKS. AKS also needs `kubectl`. The one-line installer currently provides `fdai-hub` for Linux x86-64 (including WSL2). On another platform, use **Path B (repository checkout)**.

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

Open **`http://127.0.0.1:8021`** in your browser and select **Start installation**, or open the Setup Wizard directly at **`http://127.0.0.1:8021/setup`**. If an installation is running or stopped, the first page shows its stage and the button to continue.

## Option 2: Start on an Azure Linux VM (Jumpbox / Private VNet)

Keep `fdai-hub` bound strictly to loopback (`127.0.0.1:8021`) on the VM. Do **not** expose port `8021` on a public IP or NSG rule. The `/setup` API enforces loopback Origin and CSRF boundaries by default.

### Optional: create a new Azure Linux VM and connect over SSH

If you do not already have a Linux jumpbox VM, you can provision an Ubuntu 24.04 VM and restrict SSH (port `22`) to your current public IP. These commands give the VM a public IP. If your policy does not allow one, use [Install on a private network without a public IP](#install-on-a-private-network-without-a-public-ip) instead:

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
ssh -o ExitOnForwardFailure=yes -L 127.0.0.1:8021:127.0.0.1:8021 "${ADMIN_USER}@${VM_IP}"

# Or terminal session only:
# ssh "${ADMIN_USER}@${VM_IP}"
```

> **Tip:** The jumpbox VM does not have to be in the same region as your FDAI target deployment (for example, you can run the VM in `westus3` or `eastus2` while deploying FDAI to `koreacentral`). When you finish testing, delete the temporary VM resource group with `az group delete --name "$RG" --yes --no-wait`.

### Optional: encrypt the VM's caches and temporary disk

Microsoft Defender for Cloud reports a VM without encryption at host. To avoid that finding, register the feature once per subscription **before** you create the VM, then add `--encryption-at-host true` to the `az vm create` command.

```bash
az feature register --namespace Microsoft.Compute --name EncryptionAtHost -o none
# Repeat until it prints "Registered"; this can take several minutes
az feature show --namespace Microsoft.Compute --name EncryptionAtHost --query properties.state -o tsv
az provider register --namespace Microsoft.Compute
```

For a VM that already exists, stop it with `az vm deallocate`, run `az vm update --set securityProfile.encryptionAtHost=true` with its name and resource group, and start it again.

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

Find the VM first. Paste a whole block at once. When a numbered menu appears, type the number and press Enter.

```bash
{
  IFS=$'\n'
  echo "Subscription of the VM:"
  select VM_SUBSCRIPTION in $(az account list --query "[?state=='Enabled'].name" -o tsv); do [ -n "$VM_SUBSCRIPTION" ] && break; done
  az account set --subscription "$VM_SUBSCRIPTION"
  echo "VM:"
  select VM_ID in $(az vm list --query "[].id" -o tsv); do [ -n "$VM_ID" ] && break; done
  unset IFS
  ADMIN_USER=$(az vm show --ids "$VM_ID" --query osProfile.adminUsername -o tsv)
  VM_HOST=$(az vm show --show-details --ids "$VM_ID" --query "publicIps || privateIps" -o tsv)
  printf '%s\n' "ADMIN_USER=$ADMIN_USER" "VM_HOST=$VM_HOST"
}
```

Then open the tunnel:

```bash
# Explicit 127.0.0.1 avoids IPv6-only [::1] binding on WSL2/Linux
ssh -N -o ExitOnForwardFailure=yes -L 127.0.0.1:8021:127.0.0.1:8021 "$ADMIN_USER@$VM_HOST"
```

If you can reach the VM only through Azure Bastion, tunnel SSH through Bastion instead. Run this block in the same terminal, and keep the terminal open:

```bash
{
  echo "Bastion:"
  select BASTION_ID in $(az network bastion list --query "[].id" -o tsv); do [ -n "$BASTION_ID" ] && break; done
  az network bastion tunnel \
    --name "$(basename "$BASTION_ID")" \
    --resource-group "$(az resource show --ids "$BASTION_ID" --query resourceGroup -o tsv)" \
    --target-resource-id "$VM_ID" \
    --resource-port 22 --port 50022 &
  sleep 10
  ssh -N -o ExitOnForwardFailure=yes -p 50022 -L 127.0.0.1:8021:127.0.0.1:8021 "$ADMIN_USER@127.0.0.1"
}
```

Then open **`http://127.0.0.1:8021/setup`** in your local browser. Because the browser connects to `127.0.0.1:8021`, all CSRF and same-origin protections work without opening inbound VM ports. In Step 1 of the wizard, expand **Sign-in options** and check **Use device code sign-in** if you need to re-authenticate from a headless VM.

## Install on a private network without a public IP

Follow this section when the FDAI Console must not have a public address. ACA and AKS both support it. The Console gets internal ingress only, and you reach it through a VPN, ExpressRoute or a peered VNet.

A private VNet has no default outbound access, so choose how FDAI reaches Azure and the Release Hub:

| Outbound path | Traffic | Public IPs in the FDAI installation |
|---------------|---------|-------------------------------------|
| **Through a hub (UDR)** `udr` | A route table sends all outbound traffic to the internal load balancer or firewall of your hub VNet | None |
| **NAT gateway** `nat` | A NAT gateway in the FDAI resource group | One, for outbound traffic only |

### What to prepare in the hub

Ask your network team for these items. The hub can be in another subscription of the same Microsoft Entra tenant.

| Item | Requirement |
|------|-------------|
| Hub VNet | The wizard lists the VNets that your account can read, so you need the name only. |
| Next hop IP (`udr` only) | Private IP of an Azure Firewall, or of a Standard internal load balancer with an HA ports rule. The firewall VMs behind it have IP forwarding turned on. |
| VPN or ExpressRoute gateway | In the hub VNet, in the `Succeeded` state. Your PC connects through it. |
| DNS for VPN users | A DNS server in the hub that forwards to Azure DNS (`168.63.129.16`), such as an Azure DNS Private Resolver inbound endpoint. VPN clients use it to resolve the private Console address. |
| Firewall rules (`udr` only) | Outbound access to the addresses that the wizard lists in Step 3. |
| Permission on the hub VNet | `Network Contributor` creates both sides of the peering automatically. Without it, the wizard shows the commands for an administrator who has this role on both the hub VNet and the FDAI VNet. |

### 1. Create a jumpbox VM without a public IP

Skip this step if you already have a Linux VM that you can reach through the VPN. The jumpbox subnet needs its own outbound path, such as the hub firewall or a NAT gateway.

On your PC, sign in with `az login`, then choose the hub. Paste a whole block at once. When a numbered menu appears, type the number and press Enter.

```bash
{
  IFS=$'\n'
  echo "Hub subscription:"
  select HUB_SUBSCRIPTION in $(az account list --query "[?state=='Enabled'].name" -o tsv); do [ -n "$HUB_SUBSCRIPTION" ] && break; done
  az account set --subscription "$HUB_SUBSCRIPTION"
  echo "Hub VNet:"
  select HUB_VNET_ID in $(az network vnet list --query "[?subnets[?name=='GatewaySubnet']].id" -o tsv); do [ -n "$HUB_VNET_ID" ] && break; done
  echo "Subnet for the jumpbox:"
  select JUMPBOX_SUBNET_ID in $(az network vnet show --ids "$HUB_VNET_ID" --query "subnets[].id" -o tsv | grep -Ev '/(Gateway|RouteServer|Azure[A-Za-z]*)Subnet$'); do [ -n "$JUMPBOX_SUBNET_ID" ] && break; done
  unset IFS
  LOCATION=$(az network vnet show --ids "$HUB_VNET_ID" --query location -o tsv)
  HUB_RG=$(az network vnet show --ids "$HUB_VNET_ID" --query resourceGroup -o tsv)
  VPN_CLIENT_CIDR=$(az network vnet-gateway list --resource-group "$HUB_RG" --query "[].vpnClientConfiguration.vpnClientAddressPool.addressPrefixes[] | [0]" -o tsv)
  [ -n "$VPN_CLIENT_CIDR" ] || read -rp "Address range of your PC network, such as 10.0.0.0/24: " VPN_CLIENT_CIDR
  echo "Finding a VM size that is available in $LOCATION..."
  VM_SIZES=$(az rest --method get --url "https://management.azure.com/subscriptions/{subscriptionId}/providers/Microsoft.Compute/skus?api-version=2021-07-01&\$filter=location eq '$LOCATION'" --query "value[?resourceType=='virtualMachines' && length(restrictions[?type=='Location'])==\`0\`].name" -o tsv)
  for VM_SIZE in Standard_B2als_v2 Standard_B2s_v2 Standard_B2s Standard_D2as_v5 Standard_D2s_v5 Standard_D2s_v3 ""; do
    grep -qx "$VM_SIZE" <<<"$VM_SIZES" && break
  done
  printf '%s\n' "LOCATION=$LOCATION" "VPN_CLIENT_CIDR=$VPN_CLIENT_CIDR" "VM_SIZE=$VM_SIZE"
}
```

If `VM_SIZE` is empty, the region offers no suitable size to this subscription. Choose a hub in another region or ask for quota. Otherwise, create the VM in the same terminal. To encrypt its caches as well, see [Optional: encrypt the VM's caches and temporary disk](#optional-encrypt-the-vms-caches-and-temporary-disk) first:

```bash
{
  JUMPBOX_RG="rg-fdai-jumpbox"
  az group create --name "$JUMPBOX_RG" --location "$LOCATION" -o none

  # No public IP, and no SSH rule yet
  VM_IP=$(az vm create \
    --resource-group "$JUMPBOX_RG" \
    --name vm-fdai-jumpbox \
    --location "$LOCATION" \
    --image Ubuntu2404 \
    --size "$VM_SIZE" \
    --subnet "$JUMPBOX_SUBNET_ID" \
    --public-ip-address "" \
    --nsg-rule NONE \
    --admin-username azureuser \
    --generate-ssh-keys \
    --query privateIpAddress -o tsv)

  # Allow SSH only from VPN clients
  az network nsg rule create \
    --resource-group "$JUMPBOX_RG" \
    --nsg-name vm-fdai-jumpboxNSG \
    --name allow-ssh-from-vpn \
    --priority 1000 \
    --direction Inbound \
    --access Allow \
    --protocol Tcp \
    --source-address-prefixes "$VPN_CLIENT_CIDR" \
    --destination-port-ranges 22 \
    -o none

  echo "VM_IP=$VM_IP"
}
```

### 2. Connect through the VPN and install `fdai-hub`

Connect the VPN on your PC, then open one SSH session that also forwards port `8021`:

```bash
VM_IP=$(az vm list-ip-addresses --resource-group rg-fdai-jumpbox --name vm-fdai-jumpbox --query "[0].virtualMachine.network.privateIpAddresses[0]" -o tsv)
ssh -o ExitOnForwardFailure=yes -L 127.0.0.1:8021:127.0.0.1:8021 "azureuser@$VM_IP"
```

For a VM that you did not create in step 1, use the menu in [Tunnel port `8021`](#3-tunnel-port-8021-from-your-operator-pc). If port `8021` is already in use on your PC, forward another local port, such as `-L 127.0.0.1:18021:127.0.0.1:8021`, and open `http://127.0.0.1:18021/setup` later.

In the SSH session, [install the base tools](#optional-install-prerequisites-on-a-clean-linux-vm), [install `fdai-hub`](#1-install-fdai-hub-or-clone-the-repository-on-the-linux-vm) and run `az login --use-device-code`.

### 3. Start `fdai-hub` with the private network options

Run only one of these commands. To go through a hub without any public IP:

```bash
FDAI_BOOTSTRAP_EXECUTE=1 fdai-hub start --lang en --region koreacentral --runtime aca \
  --network-mode private-backends --egress-mode udr
```

To use a NAT gateway with one outbound public IP (also select a hub VNet in the wizard, so that VPN users can reach the Console):

```bash
FDAI_BOOTSTRAP_EXECUTE=1 fdai-hub start --lang en --region koreacentral --runtime aca \
  --network-mode private-backends --egress-mode nat
```

- For AKS, use `--runtime aks`. Use `--network-mode full-private` to make the AKS API server private too.
- You choose the hub VNet and the next hop from a list in Step 2 of the wizard. To set them in advance, use `--hub-vnet-id` and `--egress-next-hop-ip`.

> **Check the version first:** Older versions ignore these options without an error and can create a public IP. Before you continue, confirm that Step 2 of the wizard shows **Outbound path** when a private isolation mode is selected. If it does not, stop and [upgrade `fdai-hub`](#upgrading-fdai-hub-itself).

Open **`http://127.0.0.1:8021/setup`** on your PC.

### 4. Check the network and deploy

1. In Step 2, select the **Target subscription**. It can differ from the hub subscription.
2. Under **Network isolation & Private Endpoints**, confirm the isolation mode and the outbound path.
3. Select the **Hub VNet** and the **Next hop**. The wizard searches the subscriptions of your account and preselects a value when only one fits. If your hub is missing, get `Reader` access to it and select **Search again**, or select **Enter manually**.
4. If you already created the peering, select it under **Peering**. The list shows the VNets of the target subscription and region that are connected to the hub, and FDAI is installed into the VNet and resource group of your choice. Otherwise keep **Create a new peering** and check the **Peering name on the FDAI VNet** and the **Peering name on the hub VNet**. Both are filled in from the VNet names, for example `vnet-fdai_to_vnet-hub` and `vnet-hub_to_vnet-fdai`, and follow a new VNet name until you change them. Enter other names if your network team has another rule. Azure cannot rename a peering: to change a name later, delete both sides and create them again, either yourself or with the new names and another network test. The FDAI VNet has no connection to the hub in between, so do this before FDAI is in use. A later run finds the peering by the VNet it connects, so it uses your peering under any name. If you create it yourself, turn on **Allow forwarded traffic** on both sides.
   To install into a VNet that you prepared, create it in the target resource group. Then choose **Subnet for the applications** and **Subnet for the private endpoints**, or keep **Create a new subnet** to use a free range of the VNet. The application subnet needs `/27` or larger for Container Apps, or `/25` or larger for AKS, and nothing else may use it. Its own route table stays as it is and must send `0.0.0.0/0` to the next hop. The dry run and the deployment check all of this before the first change.
5. Select **Check hub connection**. It reads the hub, peering, address ranges and next hop, and creates nothing. While it runs, the results and the running commands appear one after another. Fix every failed row before you continue.
6. In Step 3, prepare one firewall request for the installation, the operation after it, and the updates:
   1. Open **Choose what you will connect** and select the features that you plan to use, such as Microsoft Teams, Slack, Telegram, mail, or code repositories. Only their addresses go into the request, next to the addresses that every installation needs.
   2. Select **Download the document** and give it to your network team. The document is one HTML file with the architecture diagram, the subnets and routes, each connection with its source, destination, port and reason, the DNS settings, the private endpoints, the resources and the permissions. For a PDF, print it from the browser.
   3. To send only the request text, select **Copy the firewall request**. It includes the connection from the user computers to the Console, written with the VNet range, because the exact address exists only after the installation.

   Enter the VNet range in Step 2 first. With an automatic range, the request cannot name the source. You can also deploy without the document.
7. Under **Network test**, select **Start the test** (recommended). It creates the resource group, VNet, peering and route table, then connects to every required address, and to the addresses of the features that you selected, from a temporary container inside the VNet. A blocked feature address is a warning, because only that feature needs it. Wildcard addresses cannot be tested. With a hub, the test also checks whether the computer that runs the Hub reaches the VNet on TCP `443`, so run it from the network of the Console users. A firewall that answers with a refusal instead of dropping the connection can look open. The card shows the current step and each address as soon as its result is known. If an address fails, **Details for the network team** appears below it. Select **Copy the details** and send the text to your network team: it holds the time, source range, next hop, the step where each address failed, the peering state, and what to look for in the firewall log. The deployment reuses this network.
8. Optionally, select **Start the dry run**. It asks Azure whether it accepts the planned resources, changes nothing, and shows every problem at once. It usually takes less than a minute and checks these items:
   - Azure Policy, for each planned resource
   - Region, sizes and quota, through the deployment validation of Azure
   - Names that must be unique in Azure (container registry, Key Vault, storage account, PostgreSQL server)
   - PostgreSQL in the region, and the AKS node size
   - Read-only locks, existing private DNS zones, the release and its image signatures, and the tools on this computer

   The deployment starts with the same check, and stops before the first change if Azure would refuse it. The check cannot foresee an Azure outage, or a delay while Azure creates the resources. If a finding is wrong, start the Hub with `FDAI_SKIP_PLAN_CHECK=1` to deploy without the check.
9. Select **Deploy** and confirm. To keep the subscription ID, version, and region of this installation from the Release Hub, clear **Report this installation to the Release Hub** first.

You can skip the network test and the dry run. If you deploy without a passed test, the wizard asks you to confirm that, and the deployment tests the addresses while it installs. It waits up to one hour if the firewall blocks an address that Azure needs to start the apps (`login.microsoftonline.com` and `mcr.microsoft.com`, and for AKS also `management.azure.com` and the package addresses), and continues by itself after you allow the address. Every other blocked address does not stop the installation: the log says which function does not work until you allow it, and nothing must be installed again. The 15-minute plan can expire while you wait for a firewall change; select **Create the same plan again** to continue with the same values. A new route can need a few minutes before it carries traffic, so the test tries each required address again for up to three minutes.

### 5. Confirm the result and open the Console

The Hub stores the complete output of each run in `.fdai/install-logs` of its home directory, and keeps the newest 40 runs. Beside each log is a report (`.report.md`): the result and its cause, the time of each step, blocked addresses, warnings and errors, what this run corrected, and the state of every resource at the end. Passwords, tokens and keys are removed. To download both, select **View logs**, and then **Download report** or **Download complete log**.

To repair an installation, run the same installation again. It first compares the running installation with its plan, and names what somebody changed by hand: missing resources, public access, routes, peerings, private endpoints, stopped apps, and public IP addresses. For each change it says whether it corrects it, leaves it, or stops because the decision is yours.

The deployment fails if FDAI owns an unexpected public IP. A public IP that you created in the same resource group stays, and the log names it. To check it yourself, list the public IPs in every subscription that you can use:

```bash
for SUBSCRIPTION in $(az account list --query "[?state=='Enabled'].id" -o tsv); do
  az network public-ip list --subscription "$SUBSCRIPTION" \
    --query "[].{name:name, group:resourceGroup, ip:ipAddress}" -o table
done
```

With `udr`, no row belongs to the FDAI resource group or to its managed group, whose name usually starts with `ME_` (ACA) or `MC_` (AKS). With `nat`, one row belongs to the FDAI resource group.

Open the Console address from Step 4 of the wizard on your internal network, for example over the VPN or ExpressRoute. Step 4 also shows the **Private DNS zone** of the address; public DNS does not resolve it. If you use a VPN, reconnect it once after the installation, because a client receives the route to the new VNet only when it connects.

If the account that ran the installation has no Microsoft Graph permission, as with the managed identity of a VM, Step 4 also shows **Finish the Console sign-in setup**. An Entra application administrator runs that command once. It sets the redirect addresses, the roles and the first Owner of the app registration; nobody can sign in to the Console before that.

> **AKS:** The Console service gets an internal load balancer address. Publish it through your own internal HTTPS ingress with Entra ID sign-in before users open it in a browser.

### If the private installation does not work

| Symptom | Cause and fix |
|---------|---------------|
| SSH to the jumpbox times out | The VPN is not connected, or the VM security group does not allow port `22` from the VPN client range. |
| `hub-vnet` fails | The signed-in account cannot read the hub VNet, or the resource ID is wrong. Request `Reader` on the hub VNet. |
| `next-hop` fails | The IP does not belong to an Azure Firewall or a Standard internal load balancer with an HA ports rule. |
| `address-overlap` fails | The FDAI VNet range overlaps the hub, one of its peers or the VPN client range. Enter another **FDAI VNet range** in the **Network** group of Step 2. Step 2 already refuses a range that the selected hub or its peers use, and suggests a free one. |
| A `channel:` row fails with `TCP 443` | The hub firewall blocks the address in the row name, or it does not translate (SNAT) the new VNet range or send the answers back. Correct the firewall, then test again. |
| A `channel:` row fails with `The TCP connection opens`, `TLS works` or `TLS failed` | Port `443` is open, but something on the path stops the HTTPS connection. Allow the address in the URL or application filter of the firewall, exclude it from TLS inspection, and check the packet size (MTU) on the path. |
| A `channel:` row fails with `DNS` | The new VNet cannot look up the name. If the VNet uses its own DNS servers, check that they answer the VNet range and that port `53` (UDP and TCP) to them is open. |
| The Console name does not resolve on your PC | The VPN client does not use the DNS server in the hub, or the private DNS zone is not linked to the hub VNet. Step 4 shows the command for the link; run it with an account that can change the private DNS zone and join the hub VNet. |
| Sign-in to the Console fails, or it opens without a role | The app registration is not finished. Run the command under **Finish the Console sign-in setup** in Step 4, then sign in again. |
| The name resolves but the page times out | Reconnect the VPN so that your PC receives the route to the new VNet. |

## Option 3: Run Lifecycle Hub as an always-on Azure service

When you manage multiple FDAI installations over time (signed channel upgrades, rollbacks, and drift checks), deploy Lifecycle Hub itself as a managed service rather than a temporary local tool:

- **Guided Setup Wizard deployment (fastest, recommended):** Open **`/setup`** using Option 1 or Option 2, select **Always-on Lifecycle Hub (ACA)** in Step 2, choose durable state storage (**Azure Files durable state** or **Managed PostgreSQL Flexible Server**), and deploy. Supports **2-phase Contributor + Entra Admin handoff** (FDAI Management Console deployments as a pure `Contributor` additionally pause for a one-time **Azure Subscription `Owner` or `User Access Administrator`** RBAC handoff):
  1. **Phase 1 (Azure Contributor, zero Entra permissions needed):** Leave Entra fields blank to deploy the Container App safely in fail-closed remote standby and obtain its exact HTTPS URL.
     A new Hub gets the newest published Hub image whose signature is accepted. A running Hub keeps its image. To use another image, enter it with its digest under **Always-on Hub options**. The dry run and the start of the deployment ask Azure the same questions as an FDAI installation, and check that Container Apps can pull the image without a sign-in. If something would be refused, the deployment stops before the first change.
     The Hub has its own names, such as `rg-fdai-hub-<region>-<hash>`, and does not use the naming rules that you enter for FDAI. You can enter its resource group, VNet, and Container App names. If one of its names already belongs to FDAI, or its resource group holds FDAI, the dry run and the deployment stop before the first change. A Hub that already runs is not affected.
     Azure keeps the Key Vault of a deleted Hub for up to 90 days. A new Hub with the same resource group, region, and vault name recovers that vault. With another resource group or region, the dry run says until when the name is taken.
  2. **Phase 2 (Entra Operator Auth handoff):** In Step 4, copy the generated **SPA Redirect URI** or **Entra Admin CLI** snippet for your Entra administrator, then enter the returned Tenant ID and App Client ID and click **Bind Entra Operator Auth** (or run `scripts/deployment/azure/deploy-lifecycle-hub-azure.sh --bind-entra-only`).
- **Enterprise Terraform IaC deployment:** Use the Terraform root in [infra/lifecycle-hub/README.md](../../infra/lifecycle-hub/README.md) when organizational standards require reviewed Terraform state, custom domains, or signed TUF catalog adoption policies.
- **Dedicated customer Linux VM (`systemd`):** Run `fdai-hub` under `systemd` bound to `127.0.0.1:8021` behind an internal HTTPS reverse proxy (Nginx or Caddy) with remote Entra ID operator authentication configured via `FDAI_ENTRA_TENANT_ID`, `FDAI_HUB_REMOTE_ORIGIN` (or `FDAI_LIFECYCLE_HUB_REMOTE_ORIGIN`), `FDAI_HUB_SPA_CLIENT_ID` (or `FDAI_API_AUDIENCE`), `FDAI_HUB_OPERATOR_SCOPE`, and `FDAI_HUB_OPERATOR_IDS`.

## Walkthrough: 4-step Setup Wizard (`/setup`)

1. **Step 1 - Connect Azure:** If exactly one account is signed in with `az login` on the computer that runs the Hub, the wizard checks that sign-in, connects it, and continues with Step 2. Step 2 shows the account and a **Switch account** button. With several accounts, select one. Without a valid sign-in, click **Sign in to Azure**.
2. **Step 2 - Choose target & naming convention:**
   - Choose the **Target subscription**. The active Azure CLI subscription is the default.
   - Choose what to deploy: **FDAI Management Console** (ACA or AKS) or **Always-on Lifecycle Hub (ACA)**.
   - Select runtime (**ACA** or **AKS**) and same-region database (**Self-hosted PostgreSQL 16** / **Azure Files durable state** or **Managed PostgreSQL Flexible Server**).
   - Select the network isolation mode. **Private Backends** (Private Endpoints and an internal-only Console) is selected by default; people reach the Console over a VPN, Bastion, or a peered VNet. Select **Public** for a Console that opens from the internet, and for an existing installation that is public, because its mode cannot change. A private mode also needs an outbound path; see [Install on a private network without a public IP](#install-on-a-private-network-without-a-public-ip).
   - In the same **Network** group, set the name and range of the FDAI VNet. A private mode always shows both fields; leave the range empty and the installation assigns a free /24 automatically. The hub check shows it as a warning, because Azure does not know the ranges of your on-premises network. Public access shows the defaults in one line that you can open.
   - Select the **Scope to grant read access**: a management group (default: root), the installation subscription only, or selected resource groups. This is the most that FDAI can read. You choose what it monitors later, in the Console under **Settings** > **Monitoring Scope**. If your account cannot grant a role, the installation continues and shows the commands for an administrator.
   - For Console deployments, pick **CAF Default**, **Org Standard**, or **Custom Template** in the **Organization (Prefix) & Resource Naming** card and verify every planned Azure resource name before creation. With a custom rule, the same card has fields for the abbreviations of subnets, private endpoints, private service connections, and the storage account, such as `sbn` instead of `snet`; **All abbreviations** opens the rest. If you change an abbreviation in a single name, the wizard offers to use it for all names of that type. For Always-on Lifecycle Hub deployments, optionally expand **Always-on Hub options** to customize the Container App name, container image, or inline Entra ID operator auth.
   - The wizard asks Azure whether the names with the **Global** mark (container registry, Key Vault, storage account, PostgreSQL server) can be used. If another Azure customer, another resource group, or a deleted Key Vault holds a name, the wizard shows the reason and does not create the plan until you change it. If Azure does not answer, you can continue.
   - The names and the region of your last plan are kept in `~/.config/fdai/setup-names.json` and are filled in again after you reinstall the Hub. **Use the defaults** forgets them. Subscriptions, network ranges, and other settings are not kept there.
   - Other settings, such as resource tags or the release version, have working defaults. Open **Optional settings** only to change them.
3. **Step 3 - Review & apply:** Inspect the locked resource-name manifest and plan digest. Two checks are available before the deployment: the **Network test** for a private network (recommended) and the **Dry run** (optional, 0 Azure changes). If the dry run detects Azure Policy conflicts (required tags, allowed tag values, allowed regions, or Public Network Access restrictions), adjust them inline and re-run dry-run without resetting. Then select **Deploy**, which is available when the Hub runs with `FDAI_BOOTSTRAP_EXECUTE=1`. A **For reference** row, such as the Entra app for Console sign-in, does not block the start: if your account cannot register the app, the installation finishes everything else and Step 4 shows the command for an Entra administrator.
   - While the installation runs, the screen shows the current stage, the time left, every stage with its duration, and the live log. You can close the browser window, but keep the Hub program running. **Stop the installation** asks once and then stops; the Azure resources created so far stay and cost money.
   - If a stage fails, one card shows the cause, the error message from Azure, and **Resume from stage N**. Completed stages are only checked, then skipped. **Other ways** contains the saved-state check, **Reset setup**, and the diagnostics.
    - If a blocked address can explain the failure of a `udr` or `nat` installation, **Test the network again** appears below that card. It asks before it starts, takes about 2 to 5 minutes, and keeps the installation record and the resume point. Allow the blocked addresses on your firewall, test again, then resume. You can also resume without the test. The button does not appear for a quota, policy or permission failure, or after you stopped the installation yourself.
   - If an administrator must act, the card shows the command to hand over. After the administrator runs it, select **Check and continue**.
4. **Step 4 - Ready:** The screen lists what is left to do, such as giving the Owner role to the first administrator, and then opens the verified HTTPS destination (FDAI Console or Always-on Lifecycle Hub). **Installation record** keeps the stage times and the log. For an Always-on Lifecycle Hub deployed without inline Entra auth, complete **Phase 2: Entra Operator Auth Handoff** directly from this screen.

> **Important (Console allowlist):** New private installations have no public ingress and do not use an allowlist. For a Console with public ingress, leave **Console HTTPS allowlist CIDRs** empty in Step 2 unless strict IP allowlisting is required (Console is already protected by Microsoft Entra ID Easy Auth). If you enter CIDRs, supply your **operator browser / corporate NAT public IP** (e.g. `203.0.113.10/32`) - never enter the Azure Jumpbox VM IP or a private VNet CIDR (`10.x`, `172.16-31.x`, `192.168.x`), or browsers outside that allowlist will see HTTP 403 `RBAC: access denied`.

## Select an installation for the commands below

The commands in the following sections use `$FDAI_RG` and `$CONSOLE_APP`. Run this block once in each new terminal. Paste a whole block at once. When a numbered menu appears, type the number and press Enter.

```bash
{
  IFS=$'\n'
  echo "Subscription:"
  select FDAI_SUBSCRIPTION in $(az account list --query "[?state=='Enabled'].name" -o tsv); do [ -n "$FDAI_SUBSCRIPTION" ] && break; done
  az account set --subscription "$FDAI_SUBSCRIPTION"
  echo "FDAI resource group:"
  select FDAI_RG in $(az group list --tag fdai:managed-by=fdai-lifecycle-hub --query "[].name" -o tsv | grep -Ev '^(ME|MC)_'); do [ -n "$FDAI_RG" ] && break; done
  unset IFS
  CONSOLE_APP=$(az containerapp list --resource-group "$FDAI_RG" --query "[?tags.\"fdai:component\"=='console'].name | [0]" -o tsv 2>/dev/null)
  printf '%s\n' "FDAI_RG=$FDAI_RG" "CONSOLE_APP=$CONSOLE_APP"
}
```

## Renew the client secret for Console sign-in

On Azure Container Apps, Console sign-in uses a client secret that expires one year after it was created. After that nobody can sign in. An update warns 30 days before the date. To renew the secret, [select the installation](#select-an-installation-for-the-commands-below) and run this block as an owner of the sign-in app or an Entra application administrator. The account also needs `Key Vault Secrets Officer` on the vault and `Contributor` on the resource group. If the vault has no public access, run it from a computer that reaches the private network.

```bash
{
  APP_ID=$(az containerapp auth show -g "$FDAI_RG" -n "$CONSOLE_APP" --query identityProviders.azureActiveDirectory.registration.clientId -o tsv)
  SECRET_URL=$(az containerapp show -g "$FDAI_RG" -n "$CONSOLE_APP" --query "properties.configuration.secrets[?name=='microsoft-provider-authentication-secret'].keyVaultUrl | [0]" -o tsv)
  IDENTITY=$(az containerapp show -g "$FDAI_RG" -n "$CONSOLE_APP" --query "properties.configuration.secrets[?name=='microsoft-provider-authentication-secret'].identity | [0]" -o tsv)
  VAULT=${SECRET_URL#https://}; VAULT=${VAULT%%.*}
  SECRET_NAME=${SECRET_URL##*/secrets/}; SECRET_NAME=${SECRET_NAME%%/*}
  (umask 077; az ad app credential reset --id "$APP_ID" --append --display-name fdai-console --years 1 --query password -o tsv | tr -d '\r\n' > fdai-secret.txt)
  [ -s fdai-secret.txt ] && az keyvault secret set --vault-name "$VAULT" --name "$SECRET_NAME" --file fdai-secret.txt -o none &&
    az containerapp secret set -g "$FDAI_RG" -n "$CONSOLE_APP" --secrets "microsoft-provider-authentication-secret=keyvaultref:$SECRET_URL,identityref:$IDENTITY" -o none &&
    az containerapp revision restart -g "$FDAI_RG" -n "$CONSOLE_APP" --revision "$(az containerapp show -g "$FDAI_RG" -n "$CONSOLE_APP" --query properties.latestReadyRevisionName -o tsv)"
  rm -f fdai-secret.txt
}
```

The old secret stays valid until its own date, so sign-in is not interrupted. An installation on AKS uses its own ingress and has no such secret.

## Troubleshooting

### Console shows `RBAC: access denied` (HTTP 403) right after install

In Azure Container Apps, `RBAC: access denied` is returned by the **Envoy ingress IP filter** (`ipSecurityRestrictions`), **not** by Entra ID or Azure RBAC. This occurs when `Console HTTPS allowlist CIDRs` was configured with an IP (such as a Jumpbox VM IP) that differs from your browser's public egress IP:

First [select the installation](#select-an-installation-for-the-commands-below), then list the current rules:

```bash
az containerapp ingress access-restriction list -g "$FDAI_RG" -n "$CONSOLE_APP" -o table
```

Then run only one option. Option A (recommended) removes the IP restriction when Entra ID sign-in is sufficient protection:

```bash
az containerapp ingress access-restriction remove -g "$FDAI_RG" -n "$CONSOLE_APP" --rule-name allow-cidr-1
```

Option B keeps the IP restriction and adds the public IP of your browser:

```bash
read -rp "Public IP shown by https://ifconfig.me in your browser: " BROWSER_IP && \
az containerapp ingress access-restriction set -g "$FDAI_RG" -n "$CONSOLE_APP" \
  --rule-name allow-office --ip-address "$BROWSER_IP/32" --action Allow
```

### Setup shows "A previous deployment is still running" after a Hub restart

If `fdai-hub` restarts while a deploy script is running, the script keeps running and the Setup Wizard marks the run `still_running`. You cannot continue or reset the setup until that process ends, because two deploy scripts against the same resource group would race.

1. Wait for the script to finish (after **Refresh status**, the page offers to continue), or
2. Click **Stop orphaned deployment**, type `STOP`, and confirm. The Hub sends `SIGTERM`, waits a short grace period, then sends `SIGKILL`.
3. Open **Resources in progress when it stopped**: it names the in-flight stage, the Azure resources that stage was likely creating, and the resource group. Wait about a minute, check the resource group **Deployments / Activity log**, then select **Continue the installation**.

If the banner says another Lifecycle Hub process owns the checkpoint (`bootstrap_checkpoint_locked`), use that Hub or stop it first; it cannot be stopped from here.

### Failure category `transient_in_progress`

Azure is still processing a previous operation (`AnotherOperationInProgress`, `DeploymentActive`, `ServerBusy`, or throttling). The plan itself is fine: wait 2-5 minutes, then click **Resume from stage N**. Do not start a second deployment in parallel.

### Rotate or decommission an installation (Approver)

Open **Installations** > the installation > **Administration**. Both actions require the **Approver** role (a `403` shows "requires Approver role") and are written to the audit log.

- **Rotate installation key:** paste the new Ed25519 public key (base64, 32 bytes), the new-key signature, and the current-key signature over the rotation message (domain `fdai.hub.installation-key-rotation.v1`). If the current key is lost, select **Break-glass** and give a reason of at least 10 characters. Type `rotate key <installation-id>` (or `rotate key <installation-id> break-glass`) to confirm.
- **Decommission installation:** enter a reason and type `decommission <installation-id>`. Open Plans are superseded and the installation stops accepting reports. Azure resources are not deleted.

### Local sign-in audit identity

A local Hub operator who signs in with the browser MSAL (PKCE) flow, and whose account the active Azure CLI profile cannot verify, is recorded in the audit log with auth method `entra-msal-pkce-client-asserted`. Sign in with `az login` as the same account if you need sessions recorded as Azure CLI-verified.

## Updating an already-deployed Console from `hub.msfdai.com`

Once Lifecycle Hub has deployed the FDAI Management Console (ACA or AKS), you can update it
directly to the latest published, non-recalled release on `https://hub.msfdai.com` using the
standalone `fdai-hub` binary, the repository script, or the Lifecycle Hub web UI.

### The Release Hub signing public key

The updater verifies the Ed25519 signature of the Release Hub catalog and is **fail-closed**. The
public key of `https://hub.msfdai.com` is built into `fdai-hub` and the update script, so you don't
enter or create a key for it.

You need a key only when you use another Release Hub, or when `hub.msfdai.com` announces a new
signing key and your `fdai-hub` is older. Pass `--hub-public-key <path-or-base64>`, or export
`FDAI_CUSTOMER_RELEASE_PUBLIC_KEY_B64`; a key that you give takes precedence over the built-in one.
Without a key for another Release Hub the script prints `Release Hub Ed25519 public key is required`
and exits with code `2` before any Azure change.

The Release Hub publishes its public key at `GET /v1/catalog/public-key` as JSON with `key_id`,
`algorithm` (`Ed25519`), `public_key_b64` (raw 32-byte key, base64), and `public_key_pem`:

```bash
# Fetch the Release Hub public key (base64 form for --hub-public-key)
curl --proto '=https' --tlsv1.2 -fsSL https://hub.msfdai.com/v1/catalog/public-key \
  | jq -r '.key_id, .public_key_b64'

# Export it for update-console
export FDAI_CUSTOMER_RELEASE_PUBLIC_KEY_B64="$(curl --proto '=https' --tlsv1.2 -fsSL \
  https://hub.msfdai.com/v1/catalog/public-key | jq -r '.public_key_b64')"

# Or save the PEM form to a file (also accepted by --hub-public-key and by the installer --public-key)
curl --proto '=https' --tlsv1.2 -fsSL https://hub.msfdai.com/v1/catalog/public-key \
  | jq -r '.public_key_pem' > release-hub-ed25519.pem
```

Fetching the key from the same origin you are about to trust is trust-on-first-use. Compare the
printed `key_id` with the value your FDAI release owner distributes out of band, and pin the key
once instead of re-fetching it before every update.

`--allow-unsigned` (or `FDAI_ALLOW_UNSIGNED_UPDATE_CATALOG=1`) skips signature verification and
reads the unsigned `/v1/catalog/export`. Use it **only in a lab**; never for customer or
production installations.

### Connect an existing FDAI

1. On the first page, select **Find and connect**, or open **Deploy** > **Connect existing FDAI**.
2. The Hub searches the subscription and lists each FDAI with its version and Console. Everything
   in the list is connected and stays on **Installations**. You don't name anything or run a command.
3. If one is missing, select **Not in the list? Type the resource group**.

**Manage with an agent (optional)** is for an installation that has a Lifecycle Agent and for a Hub
with an HTTPS address that the agent can reach. The command there sends the connection request from
inside the installed agent, so that the request carries the agent's own key. Then compare the key ID
and approve the request under **Cluster Approvals**.

### How an update treats the database

A new version can change the structure of the database. The update checks this before it replaces an app:

| Check | When it finds something |
|-------|-------------------------|
| **Order:** every change that is still missing, also of the versions you skipped | The update applies them in order. A change that is already there is not repeated. |
| **Space:** the size of the data, the free space, and what the change needs | The update stops. For Azure Database for PostgreSQL you can enlarge the disk with one click. |
| **Data:** the changes are tried with the stored data and undone again | The update stops and names the table and the rule that the data breaks. Changes of very large tables are not tried, because they would block the table twice. |
| **Removal:** tables, columns, or rows that the new version deletes, and parts that the earlier version still uses | The update stops until you agree. |

A stop changes nothing, and FDAI keeps running. The update never deletes data to make room.

- **Large tables:** A change can take hours with a lot of data. The page shows how many changes are done and
  which tables pause writing during that time. Each change is applied completely or not at all.
- **Interruption:** Start the update again. It continues after the last completed change. The apps
  are replaced only after all changes are done, so the earlier version keeps running until then.
- **Limits of the check:** The database keeps receiving data after the check, so the update checks again right
  before the change.

To check the database before you decide on an update, select **Check the database too** on the update page,
or run:

```bash
fdai-hub update-console --resource-group "$FDAI_RG" --dry-run --check-database
```

This check copies one image to your registry and runs one job, which it deletes afterwards. A plain check does neither.

### Database backup and restore

You have nothing to prepare. Right before the change, the update makes a copy of the database and reads it to the
end. This copy is the return point. Azure Database for PostgreSQL has automatic backups, so there the return point is
the time right before the update. After the update the page shows how many records were counted before and after it,
and offers the way back. See [Roll back an update](#roll-back-an-update).

When the volume has too little space for a backup, the update stops before the change and you choose:

- **Enlarge the volume**, and then check again. In Azure Container Apps the volume is a file share. Set a larger
  size in GiB: `az storage share-rm update -g "$FDAI_RG" --storage-account <account> -n <share> --quota <GiB>`. In
  AKS, enlarge the volume claim of `fdai-postgres`, if its storage class allows that.
- **Go on without a backup**, on the page or with `--without-database-backup`. The database then can't go back to the
  time before the update. An update that removes stored data never runs without a backup.

The backup stays on the database volume as `fdai-pre-update.dump`, and the next backup replaces it. It does
not protect you if the volume itself is deleted. To make one yourself, copy the command from the
**Database** card of the update page. In Azure Container Apps you can also run this on your PC or on the VM. It
writes `fdai-manual.dump`, which an update does not replace:

```bash
{
echo "Database container:"
select DB_APP in $(az containerapp list --resource-group "$FDAI_RG" --query "[?contains(properties.template.containers[0].image, 'pgvector')].name" -o tsv); do [ -n "$DB_APP" ] && break; done
DB_USER=$(az containerapp show --resource-group "$FDAI_RG" --name "$DB_APP" --query "properties.template.containers[0].env[?name=='POSTGRES_USER'].value | [0]" -o tsv)
DB_NAME=$(az containerapp show --resource-group "$FDAI_RG" --name "$DB_APP" --query "properties.template.containers[0].env[?name=='POSTGRES_DB'].value | [0]" -o tsv)
az containerapp exec --resource-group "$FDAI_RG" --name "$DB_APP" \
  --command "pg_dump -U $DB_USER -d $DB_NAME -Fc -f /var/lib/postgresql/data/fdai-manual.dump"
}
```

To go back to the return point of the update, use the update page or `--return-data`. Restore your own file only when that
is not enough. First restore it into a second database, which changes nothing for FDAI and shows whether the file is
complete:

```bash
in_db() { az containerapp exec --resource-group "$FDAI_RG" --name "$DB_APP" --command "$1"; }
DUMP=/var/lib/postgresql/data/fdai-manual.dump
# Needs free space for a second copy of the data
in_db "createdb -U $DB_USER fdai_restore_check"
in_db "pg_restore -U $DB_USER -d fdai_restore_check --no-owner $DUMP"
```

Continue only when that ended without an error. Stop the Core, Operator, and Console apps, so that nothing
writes, and replace the database. Everything stored after the backup is lost:

```bash
in_db "dropdb -U $DB_USER --force $DB_NAME"
in_db "createdb -U $DB_USER $DB_NAME"
in_db "pg_restore -U $DB_USER -d $DB_NAME --no-owner $DUMP"
in_db "dropdb -U $DB_USER fdai_restore_check"
```

Then start the apps in the version that belongs to the backup.

`--pre-migration-dump` saves a backup on your machine instead, but only when that machine can connect to
the database.

### Restore drill

A drill shows whether the backups of Azure Database for PostgreSQL can bring FDAI back, and how long that
takes. Azure restores its newest backup into a temporary server, a job reads all of it, and the server is
deleted. FDAI keeps running, and its own database is only read.

1. Choose the FDAI on the update page, and select **Show cost and time first** under **Restore drill**. This
   creates nothing.
2. Check the cost, the time, and the server that will be created. Then select **Start the restore drill**.
3. Keep the Hub running. You can close the browser. **Stop** also deletes the server before the run ends.
4. Enter the result in the Console under **Settings** > **System Diagnostics** > **Backup and restore**.

If the computer stops during a drill, start the Hub again. It deletes the temporary server by itself and shows
it until Azure confirms that it is gone. A drill needs a database with a private address. A database that runs
inside the installation has no Azure backup, so test its copy with `--return-data --dry-run` instead.

```bash
fdai-hub update-console --resource-group "$FDAI_RG" --restore-drill plan
```

Use `run` instead of `plan` to start the drill, and `clean` to delete what an interrupted drill left.

### Update from the CLI (`fdai-hub update-console`)

First [select the installation](#select-an-installation-for-the-commands-below).

Start with a dry run. It compares the current version with the latest release and changes nothing in the
installation. Add `--check-pull` to try the network of the apps as well (see
[What the dry run tries for real](#what-the-dry-run-tries-for-real)):

```bash
fdai-hub update-console --resource-group "$FDAI_RG" \
  --hub-public-key "$FDAI_CUSTOMER_RELEASE_PUBLIC_KEY_B64" --dry-run --check-pull
```

**Apply** the full update (database migration, then core, operator and console-v1):

```bash
fdai-hub update-console --resource-group "$FDAI_RG" \
  --hub-public-key "$FDAI_CUSTOMER_RELEASE_PUBLIC_KEY_B64" --yes
```

**Update** a single component, such as `console-v1`:

```bash
fdai-hub update-console --resource-group "$FDAI_RG" \
  --hub-public-key ./release-hub-ed25519.pem --only console-v1 --yes
```

**Update** by pulling anonymously from the source registry, without importing into the customer ACR:

```bash
fdai-hub update-console --resource-group "$FDAI_RG" \
  --hub-public-key ./release-hub-ed25519.pem --direct-pull --yes
```

In a repository checkout, `scripts/deployment/azure/update-console-azure.sh` accepts the exact
same flags. The script verifies the signed catalog through the `fdai-hub` helper, so `fdai-hub`
must be on `PATH` (or set `FDAI_ENROLLMENT_HELPER`) when you run the script directly; otherwise it
refuses to fall back to the unsigned catalog. `fdai-hub update-console` sets the helper to itself.

### `update-console` flags

| Flag | Default | Purpose |
|------|---------|---------|
| `--resource-group`, `-g` | required | Existing resource group that holds the FDAI Console installation. |
| `--hub-public-key <path-or-base64>` | `FDAI_CUSTOMER_RELEASE_PUBLIC_KEY_B64` | Release Hub Ed25519 key (base64, raw-key file, or PEM file). Built in for `https://hub.msfdai.com`; required for another Release Hub unless `--allow-unsigned`. |
| `--allow-unsigned` | off | Lab-only: skip catalog signature verification, and accept images without a valid signature. |
| `--subscription`, `-s` | active `az` subscription | Subscription to scope all ARM reads and writes to, without changing your global Azure CLI default. |
| `--runtime`, `-r` | `auto` | `auto`, `aca`, or `aks`; `auto` discovers the installed runtime. |
| `--hub-url` | `FDAI_RELEASE_HUB_URL` or `https://hub.msfdai.com` | Release Hub HTTPS origin. |
| `--channel` | `FDAI_RELEASE_CHANNEL` or `RELEASE` | `RELEASE`, `RELEASE_CANDIDATE`, `DEV`, or `all`. `DEV` also requires `--allow-dev`. |
| `--version` | latest eligible | Target release as canonical SemVer (for example `0.5.7`). |
| `--only <list>` | all components | Comma-separated subset of `core-control-plane`, `operator-service`, `console-v1`; always applied in core -> operator -> console order. |
| `--acr-name <name>` | auto-discovered | Target customer ACR (5-50 lowercase alphanumeric) to import digest-pinned images into, overriding discovery. |
| `--direct-pull` | off | Pull images anonymously from the source registry instead of importing them into a customer ACR. |
| `--skip-migrations` | off | Skip the `fdai-pg-migrator` DB migration step. |
| `--skip-observer-access` | off | Do not create missing reader identities or read-only role assignments. See [Observe every subscription](azure-console-deployment.md#observe-every-subscription). |
| `--no-verify-live` | off | Skip the post-rollout external HTTPS `/healthz` and `/readyz` probe of the ACA console. ARM readback verification still runs. |
| `--allow-rollback` | off | Permit a target release older than the running one (downgrade). |
| `--override-lifecycle-agent` | off | Proceed even when a Lifecycle Agent manages the resource group. |
| `--accept-network-changes` | off | Continue although a peering, route, or private endpoint that the last run recorded is gone. Use it only when you changed the network on purpose. |
| `--dry-run` | off | Print the update plan and exit without modifying Azure. |
| `--check-database` | off | With `--dry-run`: also try the database changes with the stored data and undo them. An update always does this check. |
| `--accept-database-changes` | off | Agree that the new version removes the stored data that the check listed. |
| `--without-database-backup` | off | Change a database in the installation although its volume has no room for a backup. Without this option the update stops. Never counts for an update that removes stored data. |
| `--rollback <snapshot>` | | Go back to the version from before the update of this snapshot. |
| `--return-data` | off | With `--rollback`: take the stored data back too. With `--dry-run` it only counts what would be missing. |
| `--undo-return-data` | off | With `--rollback`: bring the data back that `--return-data` replaced. |
| `--restore-drill` | off | `plan` shows cost and time, `run` restores a backup into a temporary server and deletes it, `clean` deletes what is left. Updates nothing. |
| `--grow-database-disk <GiB>` | off | Enlarge the disk of Azure Database for PostgreSQL before the change. It can't be made smaller again and costs more. |
| `--edition <lite\|standard\|enterprise>` | installed edition | Change the edition with the update. It decides which menus the Console shows. No data is deleted and no Azure resource is added. Works also when the version is already current. |
| `--yes`, `-y` | off | Skip the confirmation prompt. Required in non-interactive shells (otherwise exit code `2`). |

Other flags: `--allow-dev`, `--ca-console-name`, `--ca-operator-name`, `--ca-core-name`,
`--aks-cluster`, `--k8s-namespace` (default `fdai`). Run `fdai-hub update-console --help` for the
full usage. Exit codes: `0` success, no-op, or dry-run; `1` update failure (after automatic
rollback); `2` invalid input, missing public key, or non-interactive run without `--yes`; `3`
downgrade without `--allow-rollback`, Lifecycle Agent detected, a change made by hand that would
make the update fail, or a database that is not ready for the change.

### Update from the web: Direct Update panel

1. On the first page, select **Choose an FDAI to update**, or open **Deploy** > **Update existing
   FDAI**.
2. Under **Choose the FDAI to update**, pick one from the list. The Hub searches the subscription
   for ACA and AKS installations when the page opens, which takes about 15 seconds the first time.
   A single installation is chosen for you. If the account can use several subscriptions, choose
   the one to search. The page then shows the subscription name, the current and the new version, the
   network, and a diagram of the installed resources.
   If the FDAI is not in the list, select **Not in the list? Type the resource group**. An AKS
   installation is listed only when its cluster has the tag `fdai:component=aks-runtime`, which
   the installer sets.
3. To change the edition too, choose it under **Edition**. Without a choice the installed edition stays. Standard and
   Enterprise show more menus, but until the installation is activated for them, FDAI only watches and says so on every page.
   `--rollback` does not change the edition back; choose the earlier one here instead.
4. Select **Start the check**. The check takes about two minutes and changes nothing. To choose
   another version or channel, or only some of the apps, open **Version and options** first.
5. See under **Database** whether the check covered the database. With a lot of data, or after skipping several
   versions, select **Check the database too** first. If something is in the way, the page names
   the cause and offers the next step, such as a larger disk. If somebody stopped the database, the page shows the
   command that starts it. The update also starts stopped apps by itself, the database first.
6. See in the diagram which apps will be replaced, then select **Start the update**. The update does
   exactly what was checked. You type the resource group name to confirm only when a risky option is
   on, such as skipping DB migrations, allowing an older version, enlarging the disk, agreeing to a removal, or going on without a backup.
7. The progress view shows the current stage, the time left, the state of each app, and the live log.
   You can close the window, but keep the Hub program running. At the end, select **Open Console**.

Live updates from the web UI require starting `fdai-hub` with `FDAI_BOOTSTRAP_EXECUTE=1`
(for example `FDAI_BOOTSTRAP_EXECUTE=1 fdai-hub start`). Without it you can only run the
check, and the page offers **Copy the command** instead of the update button.

- **Stop:** Stopping asks for confirmation and names the current stage. You can't stop while the
  database is changing.
- **Blocked addresses:** When an update fails because an address can't be reached, the page lists the
  addresses to open and whether to allow them for the computer or in Azure. **Copy the request for the
  network team** copies the text to send.
- **Status polling:** If the Hub cannot be reached, polling backs off and the page shows
  since when the status is unavailable.
- **409 `catalog_trust_not_configured`:** The Hub is connected to a Release Hub other than
  `hub.msfdai.com` and has no public key for it. Register it once: open **Release Hub & Trust**, compare the shown key ID with the Release Hub Trust page,
  select **Fill form for review**, enter a reason, and select **Approve signing public key**. The CLI
  takes the key with `--hub-public-key`. A Hub older than v0.2.49 also shows this for `hub.msfdai.com`,
  because the key was not built in yet: replace the Hub as described in the next section.

### Update an FDAI behind a firewall (UDR)

Replace the Hub first when it is older than v0.2.49. Stop the running Hub, install the current one over
it, and start it as the same user on the same computer, **from the folder where you first started it**. The
Hub keeps its state, its signing key, and the update reports in `.fdai/` of that folder. Started in another
folder, it begins without the earlier records. Only the image snapshots and the progress of an installation
are in `~/.fdai`. To find the folder, run `find ~ -name lifecycle-hub-state.json 2>/dev/null`; it is the
one that holds `.fdai/`. If you set `FDAI_LIFECYCLE_HUB_STATE_PATH`, use the same value again instead.

```bash
curl -fsSL https://hub.msfdai.com/install | sh -s -- --tool fdai-hub --dir "$HOME/.local/bin"
fdai-hub --version
FDAI_BOOTSTRAP_EXECUTE=1 fdai-hub start --lang en
```

An update needs no serial key and no Release Hub key. It needs these outbound addresses on TCP 443:

| From | Address | Purpose |
|------|---------|---------|
| Network of FDAI (firewall) | `login.microsoftonline.com` | Azure signs in with the managed identity before each image pull |
| Network of FDAI (firewall) | `mcr.microsoft.com`, `*.data.mcr.microsoft.com` | Microsoft base images of the Container Apps platform |
| Computer that runs the Hub | `hub.msfdai.com` | Release list and signatures |
| Computer that runs the Hub | `login.microsoftonline.com`, `management.azure.com`, `graph.microsoft.com` | Azure CLI |
| Computer that runs the Hub, and network of FDAI | `*.hcp.<region>.azmk8s.io` | AKS only: the API server of the cluster |
| Computer that runs the Hub | The registry that the log names as the source (`<name>.azurecr.io`) and its data address (`<name>.<region>.data.azurecr.io`) | Image signatures. The update goes on with a warning when it is blocked |

Azure copies the images from registry to registry, so the network of FDAI does not need the address of
the Release Hub or of its registry. Features of the Console can need more addresses than an update.

When the firewall blocks `login.microsoftonline.com`, the update stops before it replaces an app, and
the page names the address. When it is blocked during the replacement, Azure can take about 20 minutes to
give up. The app keeps running its earlier version during that time.

### Changes made by hand

A successful update records what it left behind: images, setting names, replica counts, the tags of the
apps and the resource group, and the network. The record holds names and fingerprints, never the values of settings. The next update
compares the installation with that record and shows each difference in the plan, before it changes
anything:

| Decision | Meaning | Examples |
|----------|---------|----------|
| Keep | The update leaves your change in place. | A setting you added, another replica count, a tag |
| Replace | The new version sets this value again. | An image you set by hand |
| Restart | The update starts what you stopped. | A stopped app or revision |
| Stop | The update would fail, so it ends before the first change and prints the repair command. | A deleted peering, route, or private endpoint |

An installation without a record says so in its first update. That update writes the record, so
detection starts with the update after it. If you changed the network on purpose, select **Continue
although the network was changed** under **Version and options**, or pass `--accept-network-changes`.

### What the dry run tries for real

An installation and an update both start with a **dry run**: it checks everything first and changes
nothing in the installation. The dry run of an update from the web page also tries the way that the
update itself will use, because settings alone can't show that a firewall is switched off:

| Check | How |
|-------|-----|
| Firewall machine | When the traffic of the apps goes to an address in a connected network, the dry run looks up the machine or the Azure Firewall behind it. If it is stopped, the update ends before the first change and shows the start command. |
| Sign-in and Azure | A temporary job named `caj-fdai-update-pull` runs in the network and with the identity of the apps. It pulls the current Console image and opens the sign-in and management addresses of Azure six times. |
| New images | A live update asks Azure to check all new images before it changes the database. |

The temporary job is deleted right after the check. The page shows one of these results:

- **Works:** Every attempt worked.
- **Unstable:** Some attempts failed. The update may fail for the same reason, so look at the firewall first.
- **Address blocked:** Azure got the image, but an address never answered. You can update, but what needs that
  address doesn't work, so ask for TCP 443 to it.
- **Failed:** Azure couldn't get the image. The page names the blocked address and the firewall.
- **Not tried:** The dry run couldn't try it, and the page says why. This never counts as passed. It is
  also the result for AKS and for an installation whose current image can't be run as a job.

### Read the report of an update

Every dry run and every live update that starts from the web page stores two files in
`update-logs/` beside the Hub state: a report and the full log. The report lists the versions, the
options, the time of each stage, warnings, changes made by hand, the final state of each app, and the
cause of a failure. Download both with **Download report** and **Download full log**, also after a
Hub restart. The files are readable only by the user who runs the Hub, secrets are removed, and the
Hub keeps the last 40 runs.

### Roll back an update

When an app doesn't start in the new version, the update puts the earlier version back by itself. The stored data stays.

To go back after an update that worked, open the update page of the installation and use the **Going back** card:

| Choice | What happens | When to use it |
|--------|--------------|----------------|
| **Go back to the earlier version** | The apps start in the earlier version. Every stored record stays. | The new version does not suit you |
| **Take the stored data back too** | The page first counts the records that were added since the return point. After you agree, the data also goes back. | The data itself is wrong after the update |
| **Use the later data again** | Undoes the second choice. | You went back with the data and miss something |

Going back with the data also undoes later changes of older records, and the count does not show these. The replaced
data stays in the database until the next update, so a second copy of the data needs free space. A later update replaces
the return point.

For Azure Database for PostgreSQL, Azure restores its backup into a temporary server first. This can take from 10 minutes
to some hours. The data is copied from there into your server, whose name and address stay. The temporary server is
deleted at the end, also after a failure. Azure charges for the hours in which it exists. The way back is open as long as
Azure keeps the backup of that time.

The card appears on the computer that ran the update, because the record of the update is stored there under
`~/.fdai/update-snapshots/`. In a terminal, choose the update first:

```bash
select SNAPSHOT in $(ls ~/.fdai/update-snapshots/); do [ -n "$SNAPSHOT" ] && break; done
```

To take only the apps back:

```bash
fdai-hub update-console --resource-group "$FDAI_RG" --rollback "$SNAPSHOT"
```

To count the records that would be missing, without any change:

```bash
fdai-hub update-console --resource-group "$FDAI_RG" --rollback "$SNAPSHOT" --return-data --dry-run
```

To take the data back too:

```bash
fdai-hub update-console --resource-group "$FDAI_RG" --rollback "$SNAPSHOT" --return-data
```

To bring the later data back:

```bash
fdai-hub update-console --resource-group "$FDAI_RG" --rollback "$SNAPSHOT" --undo-return-data
```

### Downgrade to an older release

The updater refuses a target release older than the running one (exit code `3`). To downgrade on
purpose, name the version and pass `--allow-rollback`:

```bash
{
read -rp "Older version, such as 0.6.0: " OLDER_VERSION
fdai-hub update-console --resource-group "$FDAI_RG" \
  --hub-public-key "$FDAI_CUSTOMER_RELEASE_PUBLIC_KEY_B64" \
  --version "$OLDER_VERSION" --allow-rollback --dry-run
}
```

Review the dry-run, then re-run with `--yes` instead of `--dry-run`.

### Troubleshooting updates

| Symptom | Cause and fix |
|---------|---------------|
| Exit code `2`: `Release Hub Ed25519 public key is required` | No signing key. Pass `--hub-public-key` or export `FDAI_CUSTOMER_RELEASE_PUBLIC_KEY_B64` (see [The Release Hub signing public key](#the-release-hub-signing-public-key)). |
| `live_execute_not_enabled` (HTTP 403) | The web UI live update needs `fdai-hub` started with `FDAI_BOOTSTRAP_EXECUTE=1`. Restart it, or run the returned CLI command. |
| `catalog_trust_not_configured` (HTTP 409) | Catalog trust / public key not configured in the Hub. Configure it under Release Hub connection / catalog trust, or use the CLI with `--hub-public-key`. |
| `Lifecycle Agent detected` (exit code `3`) | A Lifecycle Agent reconciles this resource group and may overwrite manual updates. Promote the release through Lifecycle Hub, or pass `--override-lifecycle-agent` if you intend to update manually. |
| `update_guard_blocked` (exit code `3`): a change made by hand would make the update fail | Nothing was changed. Run the repair command that the plan shows, then start the dry-run again. See [Changes made by hand](#changes-made-by-hand). |
| `update_guard_blocked` (exit code `3`): the firewall is stopped | The traffic of the apps goes to a machine that is switched off, often because of a nightly shutdown. Start it with the command that the page shows, then start the dry run again. |
| `WebhookValidationTimeout` | Azure couldn't check the new image within its time limit. The usual cause is a firewall that is stopped or that blocks the registry or the sign-in address. The dry run with the network check names the address. |
| `update_guard_blocked` (exit code `3`): `The database was not changed` | The database is not ready: too little space for the change or for a backup, data that breaks a new rule, a removal that needs your consent, or a change that still runs. The page and the log name the cause. See [How an update treats the database](#how-an-update-treats-the-database). |
| `transient_in_progress`, `update_already_running`, or "another operation in progress" | Another update or Azure operation is still running. Wait for it to finish (watch the running job in the panel or `az containerapp revision list`), then resume or retry the update. |

## Upgrading `fdai-hub` itself

`fdai-hub` has no self-update command. Re-run the installer to replace the binary in place; it
installs atomically and verifies the SHA-256 of every binary:

```bash
curl -fsSL https://hub.msfdai.com/install | sh -s -- --tool fdai-hub --dir "$HOME/.local/bin"
command -v fdai-hub
```

Stop any running `fdai-hub start` process first and start it again after the upgrade. For a source
checkout, `git pull` and re-run `make lifecycle-hub-up`.

### Verify the installer before running it

The installer (`/install`, also served as `/install.sh`) is a shell script; the Release Hub does
not publish a separate checksum for the script itself. Prefer download, inspect, then run:

```bash
curl --proto '=https' --tlsv1.2 -fsSL https://hub.msfdai.com/install -o fdai-install.sh
less fdai-install.sh

# Optional: also verify the Ed25519 signature of the download manifest
curl --proto '=https' --tlsv1.2 -fsSL https://hub.msfdai.com/v1/catalog/public-key \
  | jq -r '.public_key_pem' > release-hub-ed25519.pem
sh fdai-install.sh --tool fdai-hub --dir "$HOME/.local/bin" --public-key release-hub-ed25519.pem
```

For each binary the installer checks the `X-FDAI-SHA256` response header against
`/v1/downloads/checksums.txt` and the downloaded file's SHA-256, and with `--public-key` it also
verifies the signed `/v1/downloads/manifest.sig`. To verify a binary by hand:

```bash
TARGET=linux-x86_64   # or linux-aarch64, darwin-x86_64, darwin-aarch64
curl --proto '=https' --tlsv1.2 -fsSL https://hub.msfdai.com/v1/downloads/checksums.txt -o checksums.txt
curl --proto '=https' --tlsv1.2 -fsSL "https://hub.msfdai.com/v1/downloads/fdai-hub/${TARGET}" -o fdai-hub
grep " fdai-hub-${TARGET}\$" checksums.txt
sha256sum fdai-hub
```

## Uninstall and cleanup

```bash
# 1. Stop fdai-hub, then remove the binary
rm -f "$HOME/.local/bin/fdai-hub"

# 2. Remove local Hub state (bootstrap checkpoint, update snapshots)
rm -rf "$HOME/.fdai"            # or "$XDG_STATE_HOME/fdai" when XDG_STATE_HOME is set

# 3. Remove the Hub state and signing key in the directory where you ran `fdai-hub start`
rm -rf ./.fdai                  # lifecycle-hub-state.json, lifecycle-hub-ed25519.pkcs8

# 4. Optional: forget the names and region that a later installation fills in again
rm -f "${XDG_CONFIG_HOME:-$HOME/.config}/fdai/setup-names.json"
```

`FDAI_LIFECYCLE_HUB_STATE_PATH` and `FDAI_LIFECYCLE_HUB_KEY_FILE` override the state and key
locations; remove those files if you set them. With an own state path, `setup-names.json` is in the
same directory as the state file.

To remove the deployed FDAI Console from Azure, delete its resource group:

First [select the installation](#select-an-installation-for-the-commands-below).

```bash
# Shows what will be deleted, then asks for confirmation
az resource list --resource-group "$FDAI_RG" --query "[].{type:type, name:name}" -o table
az group delete --name "$FDAI_RG"
```

> **Warning:** `az group delete` permanently deletes **every** resource in the group, including
> the PostgreSQL database and its data, Key Vault secrets, and ACR images. Confirm the group holds
> only FDAI resources and that you have the backups you need. Azure keeps the deleted Key Vault for 7 days. If you
> install again with the same resource group, region and vault name, setup recovers that vault with
> its secrets. See [Application secrets in Key Vault](azure-console-deployment.md#application-secrets-in-key-vault).

## Common options & environment variables

| Variable or flag | Default | Purpose |
|------------------|---------|---------|
| `FDAI_BOOTSTRAP_EXECUTE=1` | unset (dry-run only) | Enables the **Deploy to Azure now** live execution option in Step 3. |
| `--region` / `FDAI_BOOTSTRAP_REGION` | `koreacentral` | Default Azure region (for example `koreacentral`, `eastus2`). |
| `--lang` / `FDAI_BOOTSTRAP_LANG` | `en` | Initial UI language (`en` or `ko`). |
| `--runtime` / `FDAI_BOOTSTRAP_RUNTIME` | `aca` | Initial compute runtime (`aca` or `aks`). |
| `--network-mode` | `private-backends` | Network isolation: `public`, `private-backends` or `full-private`. |
| `--egress-mode` | none | Outbound path of a private network: `udr` or `nat`. Required for a new private installation. |
| `--hub-vnet-id` | none | Hub VNet resource ID. Can be selected in Step 2 instead. A plan needs it with `udr`; it is optional with `nat`. |
| `--egress-next-hop-ip` | none | Private IP of the hub load balancer or firewall, for `udr`. Can be selected in Step 2 instead. |
| `--resource-group` | generated | Target resource group for the installation. |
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
