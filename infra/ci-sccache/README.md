# Shared CI Rust `sccache` Storage (Passwordless Managed Identity OIDC + Private Endpoint)

Provisions an Azure StorageV2 account in `westus3` (co-located with the `fdai-ci-docker`
Spot runners) with a private `sccache` Blob container, a 30-day lifecycle expiration
policy, a dedicated User-Assigned Managed Identity (`id-fdai-ci-sccache-wus3`) bound
to GitHub Actions via OIDC Federated Identity Credentials, and a VNet Private Endpoint
(`pep-stfdaicicachewus3-blob`) + `privatelink.blob.core.windows.net` Private DNS Zone.

Both shared access keys (`shared_access_key_enabled = false`) and public network access
(`public_network_access_enabled = false`) are disabled. The identity receives
`Storage Blob Data Contributor` scoped strictly to the `sccache` container, and
`nsg-fdai-ci-docker-wus3` allows outbound `TCP/443` exclusively to the single Private
Endpoint `/32` IP at priority `110` while keeping `DenyVirtualNetworkOutbound` at `200`.

## Provisioning Steps

1. Apply this Terraform root (requires no Entra directory app-registration privilege):
   ```bash
   terraform -chdir=infra/ci-sccache init
   terraform -chdir=infra/ci-sccache apply -var "subscription_id=<SUBSCRIPTION_ID>"
   ```
2. Enable `sccache` across `ci.yml`, `container-supply-chain.yml`, `release-hub-publish.yml`,
   `lifecycle-hub-deploy.yml`, and `cli-release.yml` by setting repository variables from
   the Terraform outputs:
   ```bash
   gh variable set SCCACHE_AZURE_STORAGE_ACCOUNT --body "$(terraform -chdir=infra/ci-sccache output -raw storage_account_name)"
   gh variable set SCCACHE_AZURE_BLOB_CONTAINER --body "$(terraform -chdir=infra/ci-sccache output -raw blob_container_name)"
   gh variable set SCCACHE_AZURE_CLIENT_ID --body "$(terraform -chdir=infra/ci-sccache output -raw oidc_client_id)"
   gh variable set SCCACHE_AZURE_TENANT_ID --body "$(terraform -chdir=infra/ci-sccache output -raw oidc_tenant_id)"
   ```
   Every workflow runs `sccache --start-server` before exporting `RUSTC_WRAPPER`: VNet
   runners (`fdai-ci-docker`) use the Private Endpoint automatically, while runners outside
   the VNet (or fork PRs) fail open and fall back cleanly to local/Actions Cargo caches.
