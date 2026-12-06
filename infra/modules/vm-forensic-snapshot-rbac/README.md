# Opt-In VM Forensic Snapshot RBAC Module

Grants the minimum scope-bounded custom Azure role (`FDAI VM Forensic Snapshot Reader`) required
for **Dual-Lock Danger Zone** Agentless OS Disk Snapshot forensic inspection on out-of-band VM
deployments.

## Security Invariants

- **Scope-Bounded Only:** `target_scope_id` accepts only an explicit Azure Resource Group or Virtual
  Machine ARM resource ID; subscription-wide and management-group scopes are rejected.
- **Private Network Enforced (`allow_private_only = true`):** Requires a
  `Microsoft.Compute/diskAccesses` Private Link resource so temporary snapshots stay strictly
  `networkAccessPolicy = AllowPrivate` (public SAS `AllowAll` is prohibited).
- **Exfiltration & Mutation Blocked:** `not_actions` explicitly denies `disks/beginGetAccess`,
  `images/write`, `galleries/*/write`, `virtualMachines/{write,delete,capture,runCommand,runCommands/*}`,
  `*/listKeys`, `*/listSecrets`, and Key Vault secret data actions.

## Example Usage

```hcl
module "vm_forensic_snapshot_rbac" {
  source = "./modules/vm-forensic-snapshot-rbac"

  target_scope_id         = azurerm_resource_group.app.id
  scanner_principal_id    = azurerm_user_assigned_identity.code_scanner.principal_id
  allow_private_only      = true
  disk_access_resource_id = azurerm_disk_access.fdai_private.id
}
```
