# Docker CI runner scaler

This standalone Terraform root keeps the Spot VMs from [`infra/ci-runner`](../ci-runner/README.md)
available. Two callers run [`reconcile.sh`](reconcile.sh):

- [`ci-runner-demand.yml`](../../.github/workflows/ci-runner-demand.yml) runs it about every 20 seconds
  for three and a half minutes after a workflow that needs these runners is requested. A waiting job gets a demand VM
  about one minute after it is queued.
- A Container Apps Job runs it every five minutes. It recovers evicted baseline VMs, releases idle demand
  VMs, and covers anything the workflow misses, such as a rerun, which GitHub does not announce.

## What one pass does

| VM | Observed state | Action |
|---|---|---|
| Baseline | Stopped or deallocated | Start it, whatever stopped it: Spot eviction, an operator, or a platform policy |
| Demand | Deallocated | Start it only for waiting jobs that running VMs cannot absorb |
| Demand | Stopped by its own idle timer | Deallocate it, so compute billing ends |
| Any | Tagged `fdai:ci-hold=true` | Leave it alone |

A demand VM powers itself off after 15 minutes without a job. It stops its runner service first,
so GitHub cannot assign a job to a host that is shutting down.

If Azure has no Spot capacity, the start fails, the Job execution is marked `Failed`, and the next
pass tries again.

An evicted job is not resumed. [`ci-rerun-stopped.yml`](../../.github/workflows/ci-rerun-stopped.yml) runs the
failed jobs of a pull request check again, once, when `rerun-stopped.sh` finds that every one of them lost
its runner. A run with any other failure stays red. Runs on main, builds, releases, and deployments are never
run again automatically, because a passed CI run on main publishes a version: rerun those from GitHub
after checking their effects.

`workflow_paths` must list every workflow that has jobs for this pool. Waiting jobs of a workflow that
is not listed don't start a demand VM. List the same workflows in `ci-runner-demand.yml`: their names
under `workflows`, and their paths in `WORKFLOW_PATHS`.

## Access

The managed identity can read, start, and deallocate VMs in one resource group. It cannot create,
delete, or run commands on them. Workflow code on the main branch may sign in as this identity through a
federated credential; pull requests cannot. `ci-runner-demand.yml` checks out only main and uses no
content of the run that triggered it.

No GitHub credential is stored. The workflow uses its own short-lived token. The Container Apps Job reads
job status of the public repository anonymously, within 60 calls an hour per address. One pass makes at most four calls, and none
when every VM already runs. The scaler uses the runners' NAT address, so anonymous GitHub calls made
by CI jobs share that budget. When GitHub is unreachable or the budget is spent, baseline recovery
still works and no demand VM starts.

Without a credential the scaler cannot read runner registration status. It logs a warning when jobs
wait although VMs look free, which usually means a runner service is offline.

## Operate

Hold a VM for maintenance, then release it:

```bash
az vm update -g "$RG" -n "$VM" --set 'tags."fdai:ci-hold"=true'
az vm update -g "$RG" -n "$VM" --remove 'tags."fdai:ci-hold"'
```

To stop all automatic starts, suspend the schedule by destroying only the Job:
`terraform -chdir=infra/ci-runner-scaler destroy -target=azurerm_container_app_job.scaler`.

Recent results are in the Job's execution history. `PREWARM=<count>` starts demand VMs ahead of a
known burst when set on a manual execution.

## Provision

Apply `infra/ci-runner` first with this root's subnet range in `extra_address_spaces`. Then initialize
the explicit local backend with a private state path outside source control, and apply a reviewed plan.
Run `tests/reconcile.test.sh` and `terraform test` after every change.

Then set the repository variables that turn the workflow on. Without the first one it is skipped:

| Variable | Value |
|---|---|
| `FDAI_CI_SCALER_CLIENT_ID` | Output `client_id` |
| `FDAI_CI_SCALER_TENANT_ID` | Output `tenant_id` |
| `FDAI_CI_SCALER_RESOURCE_GROUP` | `resource_group_name` |
