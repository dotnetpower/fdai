# Docker CI runner scaler

This standalone Terraform root keeps the Spot VMs from [`infra/ci-runner`](../ci-runner/README.md)
available. A Container Apps Job runs [`reconcile.sh`](reconcile.sh) every five minutes.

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
pass tries again. An evicted job is not resumed: rerun it from GitHub after checking its effects.

`workflow_paths` must list every workflow that has jobs for this pool. Waiting jobs of a workflow that
is not listed don't start a demand VM.

## Access

The managed identity can read, start, and deallocate VMs in one resource group. It cannot create,
delete, or run commands on them. No GitHub credential is stored: job status of a public repository is
readable anonymously, within 60 calls an hour per address. One pass makes at most four calls, and none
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
