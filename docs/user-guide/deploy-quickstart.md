---
title: Deploy Quickstart
description: Deploy FDAI to Azure with signed Release Hub images or with an explicit source build.
derives_from: [{ source: docs/roadmap/deployment/hub-image-deployment.md, sha: 3a968e89322bee3a77639ff5ba5afbe2a522e4e8 }]
---

# Deploy Quickstart

You can deploy FDAI to your own Azure subscription from a clone of the repository after one
interactive Azure sign-in. By default, the command verifies the newest signed Release of
`https://hub.msfdai.com` and deploys its prebuilt images. You need the Release public key, but no
private signing key and no GitHub setup. With `--source .`, the command builds the images from your
clone instead and needs neither a Hub nor a published Release.

Both paths run the same deployment script,
[`deploy-console-azure.sh`](azure-console-deployment.md#quick-deployment-with-deploy-console-azuresh).

## Choose a deployment path

| Environment | Start with | What you need |
|-------------|------------|---------------|
| Connected clone deployment | Run `az login`, then `scripts/deployment/azure/fdai-up.sh --hub-public-key <trusted-public.pem> --region <region>` from your clone | The Release public key and access to `hub.msfdai.com` |
| Explicit source build in your own subscription | Run `az login`, then `scripts/deployment/azure/fdai-up.sh --source . --region <region>` | Docker, to build the images on your machine |
| Guided setup, or a network without public endpoints | [Lifecycle Hub](lifecycle-hub-get-started.md) | A machine that can reach `hub.msfdai.com` and Azure |

> **Offline installation isn't available in this version.** No FDAI command builds or installs an
> offline package. `fdai-up.sh` and `fdaictl` refuse `--offline-kit` before they change anything.
> The [Disconnected Deployment](../roadmap/deployment/disconnected-deployment.md) document describes
> the intended design.

GitHub Actions tests the repository. It is not the tenant deployment transport.

## Deploy from a clone

### Prerequisites

Before you start, confirm the following requirements:

- **Workstation:** Linux x86-64 with Bash, `git`, `curl`, `jq`, `openssl`, Azure CLI, and the Rust
  stable toolchain (`rustup` / `cargo`). Windows users can use WSL2 with these tools inside Linux.
- **Database client:** `psql` for the default managed PostgreSQL server. The script checks this
  before it changes anything.
- **Runtime tools:** `kubectl` for `--runtime aks`, and Docker for `--source`.
- **Azure permissions:** See
  [Prerequisites](azure-console-deployment.md#prerequisites) for the Azure and Microsoft Entra roles.
- **Azure capacity:** The selected region needs capacity for the runtime and for PostgreSQL.
- **Release public key:** For the default path, get the public PEM from your FDAI release owner. The
  Hub also shows it at `https://hub.msfdai.com/v1/catalog/public-key`, but a key from the server
  that you want to check proves little by itself. Compare its `key_id` with the value from the
  release owner. Never supply a private key.

### Install the command once

This step is optional. The `fdai-up.sh` wrapper runs from your clone without installing anything;
install `fdaictl` only when you want to run the same command from any directory.

Cloning the repository does not automatically register shell commands. From the cloned repository
root, install the Pure-Rust `fdaictl` binary into Cargo's user bin directory (`~/.cargo/bin`):
If you already cloned FDAI, skip the first two commands and start in the repository root.

```bash
git clone https://github.com/dotnetpower/fdai.git
cd fdai
cargo install --path tools_rs/fdai-deployment-cli --bin fdaictl --locked
```

The `--locked` flag constrains runtime dependency versions to the repository `Cargo.lock`. The
binary is built directly from your checkout without Azure login, FDAI maintainer key, `sudo`,
Python, or deploying Azure resources. Stop if installation fails; do not continue with an older
executable.

Ensure `~/.cargo/bin` is on your `PATH`, then verify the command:

```bash
export PATH="$HOME/.cargo/bin:$PATH"
command -v fdaictl
fdaictl
fdaictl version
fdaictl provision azure --help
```

`command -v` should resolve `fdaictl` inside `$HOME/.cargo/bin`. The command then works outside the
cloned directory too. Bare `fdaictl`, `version`, and `--help` do not sign in or deploy.

| If you see | Check or action |
|------------|-----------------|
| `cargo: command not found` | Install the Rust stable toolchain via [rustup](https://rustup.rs/), then reopen the terminal. |
| `fdaictl: command not found` | Confirm `$HOME/.cargo/bin/fdaictl` exists and add `export PATH="$HOME/.cargo/bin:$PATH"` to your shell profile. |
| A different `fdaictl` is selected | Inspect `type -a fdaictl`. Resolve the conflicting executable instead of blindly overwriting it with `--force`. |
| Changes in the clone do not appear | The installed binary is a snapshot. From the updated repository root, rerun `cargo install --path tools_rs/fdai-deployment-cli --bin fdaictl --locked --force`. |
| Bare `fdaictl` still reports a required command | The selected installation predates the Pure-Rust CLI. Verify `command -v fdaictl`, then reinstall from the updated clone using the locked Cargo command above. |

For local CLI development, invoke `cargo run --locked -p fdai-deployment-cli -- ...` directly from
the repository root so source edits take effect without reinstalling. Normal adopters should use the
snapshot installation or `scripts/deployment/azure/fdai-up.sh` above.

### Explore commands safely

| Command | What you see |
|---------|--------------|
| `fdaictl` or `fdaictl --help` | Command descriptions and a short getting-started example |
| `fdaictl provision` | Deployment commands |
| `fdaictl provision azure --help` | Required artifact-source choice, Release Hub and source options, and defaults |
| `fdaictl --version` | Installed version; `fdaictl version --output json` remains available for scripts |

These discovery commands print static text and exit successfully without Azure access, downloads,
deployment-state changes, or input prompts. To execute a leaf command, supply its required options.
Invalid commands, incomplete arguments, and conflicting artifact sources still return usage error
`2` with a next-help hint; they do not start a deployment. Use full long-option names, not abbreviations.

### Run the deployment

Check the selected subscription, preview the plan, then deploy in your chosen Azure region:

```bash
az login
az account show --query '{subscription:id,name:name}' --output table
git clone https://github.com/dotnetpower/fdai.git
fdai/scripts/deployment/azure/fdai-up.sh \
  --hub-public-key /trusted/release-hub-public.pem --region koreacentral --dry-run
fdai/scripts/deployment/azure/fdai-up.sh \
  --hub-public-key /trusted/release-hub-public.pem --region koreacentral
```

In Release Hub mode, the command does the following:

1. Verifies the Ed25519 signature of the catalog and of the selected Release. If this fails, the
   command stops. It never builds images instead.
2. Checks out the exact signed source commit in `.fdai/release-checkouts/` inside your clone, unless
   your clone already is that commit. Your own branch and files stay as they are.
3. Runs the deployment script of that commit. The script imports the images by digest into your own
   registry, applies the database migrations, and deploys Core, the Operator service, and the Console.

`--dry-run` does steps 1 and 2 and then prints the plan and the resource names without changing Azure.
In an interactive terminal, the script also asks before it creates resources. Without a terminal, it
starts at once.

To select another Release, use `--hub-channel RELEASE_CANDIDATE` or `--hub-release <version>`. See
[Deploy with Release Hub images](../roadmap/deployment/hub-image-deployment.md) for every option.

If you see that the signed commit can't be checked out, your clone doesn't contain it. Run the
`git fetch` command from the message, then start again.

### Rerun or update

- **After an interrupted run:** Run the same command again. The script reads the real state in Azure,
  skips what is complete, and repairs the rest. Add `--hub-release <version>` to stay on the version
  that you started with, because the default selects the newest Release.
- **To update later:** Use
  [`update-console-azure.sh`](azure-console-deployment.md#update-an-existing-deployment-from-hubmsfdaicom).
- **To remove a test installation:** Run
  `fdaictl teardown azure --resource-group <rg> --confirm-delete-rg <rg>`. It deletes the whole
  resource group.

### Edition and Trial

The default edition is `lite-observe-alert`, which observes and sends alerts. It has no executor, so
it can't change any Azure resource that it observes. It has no Trial. If you
select another edition with `--edition`, a first installation in a new resource group starts one 30-day
Trial. A rerun never renews it. After the Trial, FDAI keeps observing, but new acting work needs an
entitlement for this installation. The deployment command doesn't issue one. See
[entitlements](../roadmap/deployment/hub-managed-lifecycle-entitlement.md).

Entitlement only makes capabilities available. Runtime promotion, risk checks, and human approval
remain independent controls.

## Understand the result

A successful run ends with a line that starts with `[deploy-console-azure] READY`. For Container Apps,
the line contains the Console address. To check the installation, see
[Verify a live deployment](azure-console-deployment.md#verify-a-live-deployment).

If you configure analyzer targets directly, use `resource_id` for the logical FDAI Resource and
`provider_resource_id` for the exact Azure resource ID used by metric queries. When inventory is
available, FDAI can reconcile a legacy Azure ID to its logical Resource. Without inventory, provide
both fields for metric-backed targets so detected issues and Incidents never expose the provider identity
as their target. Non-metric targets, such as Pod lifecycle evidence, use only their logical ID.

Role assignment checks need tenant permissions that the deployment doesn't grant. A tenant
administrator grants the inventory identity Microsoft Graph `User.Read.All` and
`GroupMember.Read.All` application permissions to judge subscription assignments, and `Reader` at
the tenant root management group to judge managed identity assignments. Until then, those checks
report `unknown` instead of passing. For details, see
[Deploy and onboard](../roadmap/deployment/deploy-and-onboard.md).

The script keeps the installation credential and the Trial receipt in
`~/.fdai/native-installations/`. Don't share or delete this directory.

## Internal and advanced paths

The following tools are not public tenant deployment entry points:

- `genesis-up.sh` can't run, because it starts a removed Python program. Direct Terraform runs of
  `infra/` are for contributors. The Terraform root rejects the parts that still need removed Python
  programs.
- `azd-up.sh` is a Core-only development bootstrap on Container Apps.
- Deployment workflows under `.github/workflows/` are repository CI, release, and historical
  automation. They are not supported tenant installers.

## Next steps

| To learn about | Read |
|----------------|------|
| Hosting choices, network modes, and every script option | [Deploy FDAI Console to Azure](azure-console-deployment.md) |
| Release verification and options | [Deploy with Release Hub images](../roadmap/deployment/hub-image-deployment.md) |
| Guided setup in the browser | [Lifecycle Hub Get Started](lifecycle-hub-get-started.md) |
| Complete deployment topology | [Deploy and Onboard](../roadmap/deployment/deploy-and-onboard.md) |
| Backup, audit retention, and password rotation of an in-cluster database | [In-cluster PostgreSQL operations](../runbooks/in-cluster-postgres-operations.md) |
| Recovery after an incomplete run | [Deployment Recovery](../runbooks/deployment-recovery.md) |
