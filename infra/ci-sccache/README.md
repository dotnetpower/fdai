# Shared CI Rust `sccache` Storage (Passwordless Managed Identity OIDC)

Provisions an Azure StorageV2 account in `westus3` (co-located with the `fdai-ci-docker`
Spot runners) with a private `sccache` Blob container, a 30-day lifecycle expiration
policy, and a dedicated User-Assigned Managed Identity (`id-fdai-ci-sccache-wus3`) bound
to GitHub Actions via OIDC Federated Identity Credentials. Shared access keys are disabled
(`shared_access_key_enabled = false`); the identity receives `Storage Blob Data Contributor`
scoped strictly to the `sccache` container only.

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
   When these variables are unset (or on fork PRs), every workflow gracefully falls back to
   plain `cargo build` / `cargo nextest` with zero failure.
