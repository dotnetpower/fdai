# Bootstrap (ops / hub) layer

On a policy-locked tenant that forces **every data service to private**
(`publicNetworkAccess: Disabled` on Key Vault *and* storage), a laptop cannot
write Key Vault secrets or reach a terraform remote-state backend. The deploy
must run from **inside the VNet**. This layer stands up the durable hub that
makes that possible, and it survives app rebuilds.

## What it creates

| Resource | Why |
|----------|-----|
| Ops resource group `rg-<workload>-ops-<region_short>` | Separate from the app RG so it outlives app teardowns. |
| Ops (hub) VNet + `snet-runner` + `snet-pe` | Stable network the runner lives in. |
| State storage account (private) + `tfstate` and `deployment-plans` containers | Terraform remote backend plus protected plan artifacts the runner reaches over a private endpoint. |
| Blob private endpoint + `privatelink.blob.core.windows.net` | Private resolution of the state account from the ops VNet. |
| NAT gateway + static public IP on `snet-runner` (`nat.tf`) | Explicit, durable outbound egress. The subnet originally relied on Azure "default outbound access", which is being retired: after a VM deallocate/start cycle the runner lost all outbound internet (GitHub + ARM + AAD all timed out) while the private state endpoint stayed reachable. A NAT gateway restores egress through one static IP while the VM keeps **no** public IP (no inbound exposure), and it survives deallocate/start cycles. Set `enable_public_egress = false` on a closed network: the host becomes a jumpbox rather than a GitHub-registered runner, no public IP is created at all, and the tenant supplies its own approved path to the management and identity planes. |
| Stable deploy UAMI | Survives runner VM replacement and exposes separate client and principal IDs for login and token verification. |
| Runner VM (no public IP) | `Standard_D8ds_v5` provides eight sustained vCPUs and a local SSD-backed ephemeral OS disk. The permanent runner attaches only the stable UAMI after migration. |
| Optional Azure Bastion Standard | `enable_bastion = true` adds a dedicated `AzureBastionSubnet`, native tunneling, and file copy for exact runner enrollment and state handoff. Copy/paste, IP connect, and shareable links remain disabled. |
| Role assignments | Stable deploy UAMI -> Contributor + User Access Administrator on the app RG, Network Contributor on the ops RG, Storage Blob Data Contributor on state, and EventGrid Contributor + Cognitive Services Contributor + Reader + conditional Role Based Access Control Administrator on the subscription. The condition permits only Reader, Monitoring Reader, and Cost Management Reader grants to service principals. |

The app config (`../`) peers its spoke VNet to `ops_vnet_id`, links its
private DNS zones to the ops VNet, and grants `runner_principal_id` **Key Vault
Secrets Officer** on the app vault.

## Usage

```bash
cp bootstrap.tfvars.example bootstrap.tfvars   # fill in, gitignored
export AZURE_SUBSCRIPTION_ID="<expected-subscription-id>"
export AZURE_TENANT_ID="<expected-tenant-id>"

# 1. Create the state storage account with `az` (control plane only). A
#    private + key-disabled account cannot complete terraform's data-plane
#    readiness poll from a laptop, so it is created out of band and terraform
#    references it via a data source. Copy the printed name into bootstrap.tfvars
#    (state_storage_account_name).
OPS_RG=rg-fdai-ops-krc REGION=koreacentral ./create-state-account.sh

# 2. Make sure the APP resource group exists. `create_runner_vm = true` reads it
#    as a data source to scope the runner's Contributor grant, but the app layer
#    is what creates it - so a first run on an empty subscription fails here with
#    a "resource group was not found" error. Either create the empty group first,
#    or apply this layer once with `create_runner_vm = false` (state backend and
#    networking only), run the app layer, then re-apply with the runner enabled.
az group create --name rg-fdai-dev-krc --location koreacentral --output none

# 3. Apply the ops layer (VNet, blob PE, runner VM, role assignments).
terraform -chdir=infra/bootstrap init
terraform -chdir=infra/bootstrap apply -var-file=bootstrap.tfvars
terraform -chdir=infra/bootstrap output backend_config_hint
```

The first apply keeps local state because the private backend does not exist yet. After the state
container and VNet runner are available, copy `backend.azurerm.tf.example` to `backend.tf` on a
host with private backend access and migrate the state to the dedicated
`ops/bootstrap/<environment>.tfstate` key:

`onboard.sh` replaces the copied `st....` placeholder with the created account name, writes
`bootstrap.tfvars` with mode `0600`, and passes that same valid name back to the account helper on
later runs. A rerun therefore reconciles the existing FDAI-owned account instead of creating a new
random account.

```bash
cp infra/bootstrap/backend.azurerm.tf.example infra/bootstrap/backend.tf
terraform -chdir=infra/bootstrap init -migrate-state -force-copy \
   -backend-config="resource_group_name=<ops-resource-group>" \
   -backend-config="storage_account_name=<state-storage-account>" \
   -backend-config="container_name=tfstate" \
   -backend-config="key=ops/bootstrap/<environment>.tfstate" \
   -backend-config="use_azuread_auth=true"
```

Compare the migrated lineage, serial, and managed-resource count with the local source before
retiring the local copy. The remote key becomes authoritative and allows `infra-drift.yml` to
check the bootstrap layer with the legacy platform and five independent service roots. A missing,
unreadable, or unregistered production root fails the drift run instead of reporting a partial
green result.

The `backend_config_hint` output feeds the app config's `terraform init -backend-config=...` and
the CI workflow. The approved foundation phase creates the `tfstate` and
`deployment-plans` containers from the runner over the blob private endpoint before application
planning. The application plan-only workflow verifies both containers and does not create them.
CLI-requested plans use immutable run-specific blob paths;
their metadata carries a one-hour logical expiry and never includes target ids
or secret values. Each new CLI plan run deletes allowlisted plan blobs older
than 24 hours under a bounded scan/delete cap; it never targets `tfstate` or an
unknown blob path.

Every bootstrap helper verifies both expected Azure identity axes before its
first mutation. It never infers a deployment target from whichever subscription
the current CLI profile happens to select.

## Runner registration

### Fresh-subscription foundation composition

The [genesis foundation root](../genesis-foundation/) composes this module with an
Azure Resource Manager (ARM)-managed private state account and an empty application resource
group. It selects a pinned offline image, disables automatic provider registration, and defaults
to no public egress. The separate [Genesis runner image](../genesis-runner-image/) root can build
the exact image from a pinned toolchain before Foundation planning. Registered providers, image
trust, quota, and a reachable private host remain prerequisites; neither root is an approval
mechanism.

The composition supplies `genesis_provider_context` and `genesis_state_account_id`. The account
reference must match the configured subscription, ops group, and account name. This mode skips
the AzureRM account data source, whose `ListKeys` request can otherwise put account keys in local
state even with key-based authentication disabled. Standalone bootstrap retains its existing
lookup and therefore requires secret-bearing-state protection.

The foundation owns the application group. New platform state references it using
`foundation_resource_group_context_digest`; the group must match the context tag and region.
Existing platform state retains managed ownership. Once the ownership record exists, changing
the mode is blocked. Older states should first record their existing managed mode; a matching
tag never authorizes adoption or replaces a reviewed state handoff.

The Foundation root creates both private containers through Azure Resource Manager and can add an
explicit Bastion Standard tunnel. Its dedicated subnet uses the complete Azure-required inbound
and outbound Network Security Group rule set. `genesis-foundation-apply.sh` independently reads back the
control-plane effect, `genesis-runner-enrollment.sh` enrolls and attests the exact VM, and
`genesis-foundation-state.sh` migrates state through that VM before deleting the local recovery
copy. Protected application deployment and final Console/discovery verification remain separate.
The root emits private references, never readiness.

### Offline prebuilt image

For a host without public package access, set `runner_bootstrap_mode = "offline"` and provide
`runner_source_image_id` as an exact managed-image ID or a numeric Azure Compute Gallery
image-version ID. The image must already contain the approved toolchain and no cached credentials.
Offline mode omits cloud-init entirely and requires empty `github_runner_url` and
`github_runner_token` values. Image selection alone does not attest tools, identity, or connectivity.

The default remains `online`, using the existing marketplace image and installation template.
`enable_public_egress` remains independent; set it to `false` only when an approved private route
to the Azure management and identity planes exists. State/account prerequisites, exact-plan approval,
private data-plane execution, and backend migration are unchanged.

### Genesis enrollment

The resumable Genesis path uses Azure Bastion native tunneling and the image-installed
`fdai-enroll-runner` helper. It requests a short-lived registration token through the authenticated
GitHub CLI and sends that token only through SSH standard input. The token doesn't enter Terraform,
an argument, Azure Run Command, a status record, or a receipt.

After registration, `fdai-attest-runner` verifies the exact managed identity, source revision,
toolchain digest, slot services, and GitHub label set. An immutable enrollment claim blocks a
second enrollment effect. A retry can only re-run attestation and GitHub readback.

### Online registration

These options are standalone recovery paths and aren't used by Genesis:

1. **Manual (recommended)** - leave `github_runner_token` empty, then on the VM
   (reach it via `az vm run-command invoke` or Azure Bastion):

   ```bash
   cd ~/actions-runner
   sudo -u <runner_user> ./config.sh --url https://github.com/<owner>/<repo> \
   --token <short-lived-token> \
   --labels self-hosted,fdai-deploy,fdai-deploy-candidate
   sudo ./svc.sh install <runner_user> && sudo ./svc.sh start
   ```

2. **Auto** - pass `github_runner_url` + `github_runner_token`. The token is
   short-lived (~1h) and lands in the VM's `custom_data`; prefer manual for
   long-lived hygiene.

Protected workflows authenticate with
`az login --identity --client-id "$DEPLOY_RUNNER_CLIENT_ID"`. The shared login helper verifies the
configured tenant and subscription, then requires the ARM token `oid` to equal
`DEPLOY_RUNNER_PRINCIPAL_ID`. Missing or mismatched coordinates stop before state or provider work.
Before it signs in, the helper runs `check-runner-terraform.sh`, which refuses a runner whose
Terraform is older than the validated 1.16.1. No cloud credentials are stored on the box.

The default runner uses an ephemeral OS disk on `ResourceDisk`. Keep the VM allocated because a
deallocate, redeploy, or host move resets the OS and GitHub registration. The bootstrap plan rejects
`runner_auto_shutdown_time`, and `teardown-env.sh runner-stop` verifies the live storage profile and
refuses to deallocate an ephemeral runner. Recreate the runner through a reviewed blue/green
transition when the VM size or OS placement must change.

When a reviewed blue/green transition promotes an existing candidate, set `runner_vm_name` to that
VM's current name before importing its VM and network interface into bootstrap state. The
`infra-drift` workflow reads the deployment-specific value from `DEPLOY_RUNNER_VM_NAME`. Leave the
variable empty for the canonical `vm-runner-<workload>-<env>-<region_short>` name. Bootstrap
preserves the adopted image reference; replace it only through an explicit reviewed taint.

The scheduled `infra-drift.yml` workflow runs, and reruns when changed, `check-runner-storage-posture.sh` before the bootstrap
plan. It verifies the reviewed VM size, `Local` option, `ResourceDisk` placement, and absence of an
actual managed disk resource. It also requires UserAssigned-only identity, exactly one attached
UAMI, and the configured deploy principal. Full-scope runs compare every direct Azure role on that
principal with the union of the bootstrap and platform Terraform states; a missing or extra role
fails drift. Full-scope runs also require the disposable scenario state to be absent or contain no
managed resource instance. Azure can retain a model-only OS disk ID for an ephemeral VM, so the
check confirms the disk against the ops resource group's inventory before reporting drift. A mismatch fails
the workflow with the blue/green recovery action. The bootstrap refresh plan reads structured drift
and output actions, then exits successfully only when both are empty. An adopted specialized VM
recovers its public SSH input from the protected host's `authorized_keys`; neither check changes the VM.
Use manual `scope=runner` to verify only runner storage and bootstrap state; scheduled and default
manual runs keep `scope=all` and enforce every production root.

Independent service plans use a concurrency group per service and environment. Mutating apply and
state-migration runs use one environment-wide concurrency group so two service writers cannot make
peer-isolation evidence ambiguous. Set `runner_parallelism` from 1 through 5, or run
`register-runner.sh <owner>/<repo> <ops-rg> <vm> <user> <parallelism>`, to register that many
isolated runner slots on the same VM. The slots have distinct runner names and work directories
but share the VM managed identity, so parallel plans and nonmutating checks keep one Azure
principal. Keep the default of 1 unless measured read-only concurrency justifies more slots. Review
CPU and memory contention before increasing `runner_parallelism`.

## Configuration tests

`services_rs/core-control-plane/tests/*.tftest.hcl` assert the planned configuration through `mock_provider`, so they run with no
subscription, credentials, or network:

```bash
terraform -chdir=infra/bootstrap init -backend=false
terraform -chdir=infra/bootstrap test
```

CI runs the same commands. `public_egress.tftest.hcl` covers the closed-network toggle: with
`enable_public_egress = false` the plan contains no public IP, no NAT gateway, and neither NAT
association.

## Security notes

- The stable deploy UAMI uses app-RG Contributor for resource mutation. At subscription scope it has
   EventGrid Contributor, Cognitive Services Contributor, and Reader plus conditional role delegation
   limited to Reader, Monitoring Reader, and Cost Management Reader assignments for service principals;
   it is not subscription Contributor and cannot assign privileged roles. The deploy workflow clears the Azure CLI account cache before each managed-identity
   login and selects the UAMI by client ID so newly granted roles are reflected in Terraform provider tokens.
- No public IP; access is Bastion / run-command / serial console.
- `runner_encryption_at_host_enabled = true` also encrypts the runner's local OS disk and caches. It is
  off by default because Azure refuses the VM until the subscription has the feature:
  `az feature register --namespace Microsoft.Compute --name EncryptionAtHost`. Turning it on for an
  existing runner stops the VM.
- The state account is private + versioned; a bad apply is recoverable.
- `bootstrap.tfvars` and `*.tfstate` are gitignored - never commit them.
