# Development hub network

This tool creates a small hub for testing private FDAI deployments in a hub-spoke network. The hub and
the FDAI spoke can be in different subscriptions of the same Microsoft Entra tenant. Use it to test
`--egress-mode udr` when no shared hub is available. It is not a production firewall.

## What it creates

| Resource | Purpose |
|----------|---------|
| Internal load balancer | Next hop for the default route of every spoke, and DNS server for VPN clients. |
| Linux forwarding VM | Forwards and translates outbound traffic. It has no public IP. |
| NAT gateway | Gives the forwarding VM its Internet path. Uses one public IP. |
| Point-to-site VPN gateway | Connects a workstation with Microsoft Entra sign-in. Uses one public IP. |

Both public IPs belong to the hub. A spoke that uses this hub has none.

> The gateway, NAT gateway, load balancer, and VM are billed while they exist. Destroy the stack when
> testing ends.

## Prerequisites

- Terraform 1.9 or later, and Azure CLI signed in with Contributor access to the hub subscription.
- A region where the subscription can create VMs. Check with
  `az vm list-skus --location <region> --resource-type virtualMachines`; an empty list means none.
- The `EncryptionAtHost` feature, registered once per subscription, or VM creation fails:
  `az feature register --namespace Microsoft.Compute --name EncryptionAtHost`.
- Address ranges that do not overlap any spoke, the VPN client pool, or your local network.

## Create the hub

```bash
cd tools/dev-hub-network/infra
cp terraform.tfvars.example dev.tfvars
export ARM_SUBSCRIPTION_ID="<hub-subscription-id>"
terraform init
terraform plan -var-file=dev.tfvars -out=hub.tfplan
terraform apply hub.tfplan
```

The VPN gateway commonly takes 30-45 minutes. Terraform state stays in this directory, so keep the
checkout until you destroy the stack.

For a hub created before encryption at host was added, the next apply stops the forwarding VM to turn
it on. Every spoke loses outbound traffic, and VPN clients lose DNS, until the VM runs again.

## Deploy FDAI into a spoke

Take the hub values from `terraform output`, then check them. This command changes nothing:

```bash
scripts/deployment/azure/check-network-egress.sh --subscription "<spoke-subscription-id>" \
  --network-mode private-backends --egress-mode udr \
  --hub-vnet-id "<hub_vnet_id>" --egress-next-hop-ip "<hub_next_hop_ip>"
```

Pass the same egress options to `deploy-console-azure.sh`. Add `--prepare-network` first to create only
the spoke network and test every outbound channel from inside it.

## Connect a workstation

```bash
tools/dev-hub-network/scripts/profile.sh "<region>.azurecontainerapps.io"
```

Import `.profiles/azurevpnconfig.xml` into Azure VPN Client and sign in. Reconnect after
you add or remove a spoke, because the gateway sends the routes when the client connects. Generate the
profile again only when the DNS suffixes change.

## Remove the hub

Remove the spokes or their peerings first, then run
`terraform plan -destroy -var-file=dev.tfvars -out=destroy.tfplan` and apply that plan.
