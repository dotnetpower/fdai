---
title: Deploy with Release Hub images
---
# Deploy with Release Hub images

Use a cloned checkout to install FDAI with prebuilt images selected from
`https://hub.msfdai.com`. `fdaictl` verifies the signed Release, then runs the Azure deployment
script of the signed source commit on your machine. Release Hub distributes signed metadata; it
never receives Azure credentials or applies a deployment.

> **Scope:** This is connected image bootstrap, not completion of the
> [Hub-managed lifecycle](hub-managed-lifecycle.md). Enrollment, customer configuration approval,
> installation-local policy and Agent execution retain their own contracts. A
> [source build](../../user-guide/deploy-quickstart.md) remains available explicitly, without a Hub
> dependency.

## Design at a glance

| Concern | Decision |
|---------|----------|
| Ordinary clone deployment | Select Release Hub images rather than build service images |
| Distribution endpoint | `https://hub.msfdai.com`, with an explicit HTTPS override for another approved Release Hub |
| Trust | An independently approved Ed25519 Release public key; never trust a key merely because it came with the catalog |
| Release selection | The newest published, non-recalled version in the selected channel, or an exact version, with digest-pinned images |
| Local source | A checkout of exactly the signed source commit with unmodified migrations. When the clone is another commit, the command creates a separate Git worktree of the signed commit |
| Image delivery | Import images into the installation's own registry by digest |
| Runtime | AKS or ACA, with managed or self-hosted PostgreSQL |
| Failure | Stop on missing trust, invalid signatures, expiry, recall, or source drift, before any Azure effect; never fall back to source builds |
| Licensing | Existing installation-bound Trial and entitlement rules; a catalog signature grants no entitlement or execution authority |

## Design, critique and revised boundary

**Initial design:** Replace every source build with a registry pull.

**Critique:** A mutable image tag or a digest returned beside an untrusted download does not
establish trust. Signed images can still disagree with checkout migrations. Requiring the user's
clone to already be the signed commit made the documented command fail for almost every fresh clone,
because `main` moves on after a Release.

**Revised boundary:** Keep the explicit source mode unchanged. The ordinary clone entry point
verifies the signed catalog and exact manifest, channel membership, expiry and recall, and then
deploys from a checkout of the signed commit. Import by digest, not by a mutable tag. A failed check
never starts a source build.

## Deploy from a clone

### What a Release needs

A Release can be installed this way when its signed manifest has a `source_commit`, an OCI registry,
and digests for `console-v1`, `operator-service`, and `core-control-plane`. The `pg-migrator` and
`lifecycle-agent` images are optional. Publishing metadata does not build images, prove registry
availability or grant pull access.

### Installation inputs

First obtain the Release public key through your approved independent trust channel. Keep the
public PEM outside the checkout. This is a verification key, not a signing key or an Azure
credential. Do not download an unverified replacement to make a signature failure disappear.

```bash
az login
az account show --query '{subscription:id,name:name}' --output table
git clone https://github.com/dotnetpower/fdai.git
fdai/scripts/deployment/azure/fdai-up.sh \
  --hub-public-key /trusted/release-hub-public.pem \
  --region <azure-region>
```

| Option | Meaning |
|--------|---------|
| `--hub <checkout>` | Selects this mode. `fdai-up.sh` adds it for its own clone when you don't select a source |
| `--hub-public-key <pem>` | The trusted public key. `FDAI_HUB_PUBLIC_KEY` can hold the path instead |
| `--hub-channel <channel>` | `RELEASE` (default), `RELEASE_CANDIDATE`, or `DEV` |
| `--hub-release <version>` | An exact version. The default is the newest one in the channel |
| `--hub-url <https-origin>` | Another approved Release Hub |
| `--dry-run` | Verifies the Release, checks out its commit, and prints the plan without changing Azure |

`--image-tag` and `--skip-build` apply only to source builds and are refused here.

### What the command does

1. **Finds the verifier.** It uses `FDAI_ENROLLMENT_HELPER`, then `fdai-hub` on `PATH`, and otherwise
   builds `fdai-hub` from the clone.
2. **Verifies the Release** with `fdai-hub verify-installation-release`.
3. **Prepares the source.** When the clone isn't exactly the signed commit, it adds a Git worktree
   in `.fdai/release-checkouts/<commit>`. A changed worktree is refused, not repaired.
4. **Runs `deploy-console-azure.sh`** of that commit with the Hub address, channel, and exact version.
   The script verifies the signature again before it imports images.

The workstation needs the connected prerequisites in the
[Deploy quickstart](../../user-guide/deploy-quickstart.md#prerequisites). This is not an air-gapped
installer. Release Hub supplies signed image locations, while the corresponding registry supplies
the image layers.

### Select a different path explicitly

For a Hub-independent source build, use the existing explicit source option:

```bash
fdai/scripts/deployment/azure/fdai-up.sh --source . --region <azure-region>
```

The wrapper resolves its own checkout before interpreting `--source .`. With an installed CLI,
use `fdaictl provision azure --source <checkout>` instead. Source mode does not download a
catalog. Offline installation isn't available in this version, and `--offline-kit` is refused.

## See installed environments

At the end of an installation or update from a Release Hub, the deployment script sends one report to
`POST /v1/installation-reports`. It needs neither a serial nor an account. **Deployment management >
Customer installations** lists these environments under **Installed environments**.

| Sent | Not sent |
|------|----------|
| Subscription ID, version, region, install or update | Tenant ID, resource group name, account, customer name, Console address |
| SHA-256 hash of the subscription ID and resource group name, which tells environments apart | Azure credentials, configuration, resource data |

The Hub adds the time of the first and the last report. It keeps one entry for each environment.

- **Notice and choice:** The plan shows what is sent before anything changes. `--installation-report off`
  sends nothing. The script stores that choice in the resource group tag `fdai-installation-report`, so later
  updates follow it. The Lifecycle Hub setup has the same choice next to the deployment confirmation.
- **No effect on the installation:** A report that fails prints a note, and the installation still succeeds.
- **No proof:** Anyone can send a report, so the list is marked as unverified. The Hub accepts only versions
  that it published, limits the number of reports, and never lets a report change the subscription of an entry.
  Only a [serial](hub-managed-lifecycle-entitlement.md#customer-installation-serial) enrolls an installation.
- **Storage:** With Blob storage, the reports are in `installation-reports.json` next to the catalog state, so
  they can't block a release. Otherwise they are in a file next to the state file.
- **Access:** Reading the list needs a signed-in person who may open the Hub. Sending needs no account, but only a
  Hub with a public catalog accepts reports.

### Status code before and after an update

An update asks the Release Hub for the release list before it changes anything. The preview asks too. That request
carries two values in its address: `GET /v1/catalog/export?installation=<hash>&status=<code>`. The hash is the one
from the report, and the code is the [status code](../../user-guide/lite-console/settings.md#read-the-status-code) of
the installation. The code holds no name, account, address or resource. **Installed environments** shows its meaning
and when it arrived.

- **Where the code comes from:** The Console writes `FDAI_STATUS_CODE=<code>` to its container log every 15 minutes.
  The update script reads it through Azure Resource Manager from Log Analytics, or from the log stream when no
  workspace is connected, and on AKS with `kubectl logs`. It works where the Console can't be opened from the
  computer. The Console sends nothing itself, so no new outside address is needed.
- **After the update:** The Console writes its first code two minutes after its start. The finished run doesn't wait:
  a process beside it looks for the code for up to 15 minutes and sends it with one more request for the release
  list. Nothing else is sent. If the computer is switched off before that, the state arrives with the next preview.
- **Unreadable code:** Before an update the script waits at most 10 seconds and then sends `UNREAD`, or `STOPPED` when
  the Console container app is stopped. When the update started that app again, the script reads once more before it
  replaces anything. The Release Hub names the reason: the version is older than 0.7.7 and writes no code, the app was
  stopped, or the log couldn't be read. The last known code of the same version stays visible.
- **No effect on the list:** The Release Hub returns the same signed list for any value, and stores only a valid code
  of an environment that already reported itself. When the longer address is refused, the script asks without it.
  An answer to such a request is marked `no-store`.
- **Choice:** `--installation-report off` and its tag also cover the status code. The run prints the code that it
  sends, and the update screen of the Lifecycle Hub has the same choice.

An environment from before this report appears after its next update. The list doesn't show source builds,
networks that can't reach the Hub, or a version change by the Lifecycle Agent or `--rollback`. An entry stays
after its environment is deleted; compare the time of the last report.

## See subscription deployment requests

Release Hub has an intake for self-reported deployment requests: `POST /v1/deployment-requests`
stores bounded metadata, and `GET /v1/deployment-requests` is operator-only. The deployment command
doesn't send a request today, so an installation from a clone doesn't appear in the
**Deployment requests** view. It appears under [installed environments](#see-installed-environments). A request would never prove deployment success or subscription ownership.

## Current limits

- A rerun without `--hub-release` selects the newest Release of the channel again. Pass the version to
  continue an interrupted run with the same Release.
- To change the version of an existing installation, use
  [`update-console-azure.sh`](../../user-guide/azure-console-deployment.md#update-an-existing-deployment-from-hubmsfdaicom).
- `fdaictl teardown azure` deletes the resource group of an installation from either path.

## Validation and delivery limits

Local tests establish the verification order, the exact-commit checkout, and the refusals. A dry run
against the public Release Hub also verified a published Release. They cannot establish registry
access in another subscription or an accepted Azure installation.

## Related docs

| To learn about | Read |
|----------------|------|
| Clone deployment prerequisites | [Deploy quickstart](../../user-guide/deploy-quickstart.md) |
| Explicit source build and licensing | [Source deployment](source-deployment.md) |
| Signed catalog and channel contracts | [Lifecycle releases and channels](lifecycle-releases-and-channels.md) |
| Installation-agent execution | [Hub lifecycle operator guide](../../runbooks/hub-lifecycle-operator-guide.md) |
| Delivery evidence and remaining work | [Implementation ledger](../../roadmap-implementation/deployment/hub-image-deployment.md) |
