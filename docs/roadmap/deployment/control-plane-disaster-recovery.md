---
title: Control-Plane Disaster Recovery
---

# Control-Plane Disaster Recovery

This document defines how an FDAI deployment recovers from a regional outage without creating a
second executor, losing the event recovery boundary, or treating a backup as proof of recovery.
It owns the recovery profiles, state sequence, platform constraints, failback contract, and
evidence required before a deployment can claim control-plane disaster recovery.

> **Scope:** Upstream defines the reusable recovery contract. A downstream deployment supplies
> regions, numeric recovery point objective (RPO) and recovery time objective (RTO), identities,
> resource references, owners, approvals, and measured drill evidence.
## Design at a glance

FDAI uses an active-passive regional model with exactly one write-authoritative recovery epoch.
The old epoch is fenced before the recovery runtime can consume events or execute actions. State
is restored and verified before event recovery starts, audit replay is judge-only, and traffic
changes only after dependency, identity, integrity, and canary checks pass.

The deployment selects one profile by measured objective:

| Profile | Standing secondary | Intended use | Promotion condition |
|---------|--------------------|--------------|---------------------|
| `restore` | Backup, image, Terraform state, and recovery configuration only | An RTO that permits regional reprovisioning and database restore | A drill proves the complete restore inside the approved RTO |
| `warm` | Secondary network, identities, event-bus metadata, registry replica, and disabled runtime | An RTO that the `restore` profile cannot meet | A drill proves fencing, state recovery, activation, and capacity inside the approved RTO |

Active-active execution is not supported. Read-only services may be multi-region, but Thor's
privileged executor and the event-consumption authority remain single-writer.

## Provider-neutral shadow recovery

The regional action provider exposes shadow-only operations for recovery-region provisioning,
primary fencing, bounded event replay, traffic shift, and failback. Every request binds the plan
id and revision, the proposed recovery epoch, both logical regions, the bounded scope, and the
event replay window. Every receipt reports the action, pass or fail outcome, observed epoch,
writer activity for both regions, and sanitized evidence references.

The pure shadow orchestrator evaluates failover in this order:

1. Provision or validate the recovery region without starting a writer.
2. Fence the primary writer and independently observe that it is inactive.
3. Replay only the declared event window while both regional writers remain inactive.
4. Shift simulated authority only when the recovery writer becomes the sole active writer.

A stale or non-increasing epoch is rejected before the provider is called. A failed or malformed
receipt halts the sequence and no later action is evaluated. The orchestrator does not persist a
plan transition, verify approval authenticity, acquire execution identity, or change traffic.
Those responsibilities remain with the durable coordinator and a future governed provider
binding.

Failback is a separate shadow evaluation. It requires a distinct failback approval state, a new
monotonically increasing epoch, a verified and reconciled primary target, an inactive primary
writer, and the recovery writer as the sole current writer. Its receipt must show the primary as
the sole writer. Missing evidence or a second active writer halts the evaluation.

## Required plan inputs

A production recovery plan is immutable and versioned. It records:

- **Identity:** plan id, revision, deployment profile, primary region, recovery region, and scope.
- **Business objective:** approved RPO, RTO, maximum degraded duration, and outage scenarios.
- **Authority:** requester, reliability owner, operations owner, approver, executor identity, and
  break-glass policy. The requester cannot approve the same activation.
- **Safety:** stop conditions, rollback or state-forward recovery, maximum affected resources,
  kill-switch state, and the primary fencing method.
- **State sources:** Terraform state, image digest, database recovery source, audit checkpoint,
  event recovery source, secret strategy, and configuration digest.
- **Verification:** integrity checks, identity and private-network probes, replay bounds, canary,
  application smoke checks, and cleanup checks.
- **Failback:** target region, data reconciliation method, new recovery epoch, and acceptance gate.

Missing, expired, or conflicting inputs keep the plan in `draft`. Runtime environment, fork
status, or an incident severity cannot promote the plan by itself.

## Failure domains

| Failure | Recovery response | What does not change |
|---------|-------------------|----------------------|
| Container or host | Container Apps replaces the replica | Recovery epoch and regional authority |
| Availability zone | Zone-redundant services and replicas absorb the loss | No regional failover is declared |
| Azure region | Activate the approved regional recovery plan | Safety gate, approval separation, audit requirements |
| Logical data corruption | Restore to an isolated point before corruption and verify | A healthy region does not make corrupted state acceptable |
| Identity or policy loss | Hold activation until least-privilege probes pass | Credentials are never copied from logs or embedded config |
| Event-data loss | Recover from the declared durable source and mark any gap | Event Hubs metadata recovery is not event-data recovery |

## Azure service constraints

The CSP-neutral plan records capabilities. The Azure adapter and Terraform profile enforce these
current Azure constraints:

| Service | Recovery contract |
|---------|-------------------|
| Container Apps | A Container Apps environment is regional. Regional recovery requires another environment, its own virtual network, image availability, and an explicit traffic-routing mechanism. Local container storage is never a recovery source. |
| Event Hubs | Geo-disaster recovery replicates namespace metadata, not events. A primary offset cannot be reused in the secondary namespace. The plan declares Capture, application federation, producer replay, or an accepted data gap; it also recreates RBAC and validates private endpoints. |
| PostgreSQL Flexible Server | Same-region PITR creates a new server. Geo-redundant backup restores only the latest available copy in the paired region, is asynchronous, and is not remote PITR. A stricter RPO requires a measured replica or another approved data-continuity design. |
| Key Vault | Microsoft-managed regional failover may be delayed and read-only. A tighter RTO uses separate regional vaults with an approved synchronization and rotation process. Soft delete and purge protection remain required. |
| Azure Container Registry | Geo-replication requires Premium and is eventually consistent. Activation verifies the exact image digest in the recovery region before starting compute. A tag is not evidence. |
| Storage | Recovery artifacts use a replication profile that meets the approved region and residency rules. Blob availability alone does not prove the artifact digest or freshness. |
| Terraform backend | State, lock, provider versions, and the approved plan are available outside the failed application region. Recovery never edits state manually to make an apply succeed. |

Current platform references:

- [Event Hubs geo-disaster recovery](https://learn.microsoft.com/azure/event-hubs/event-hubs-geo-dr)
- [PostgreSQL Flexible Server backup and restore](https://learn.microsoft.com/azure/postgresql/backup-restore/concepts-backup-restore)
- [Container Apps reliability](https://learn.microsoft.com/azure/reliability/reliability-container-apps)
- [Key Vault reliability](https://learn.microsoft.com/azure/reliability/reliability-key-vault)
- [Azure Container Registry geo-replication](https://learn.microsoft.com/azure/container-registry/container-registry-geo-replication)

## Recovery state sequence

Every transition checks the expected plan revision and state. A losing or stale writer reloads the
canonical record instead of guessing which activation won.

```text
draft -> ready -> approved -> activating -> primary_fenced
      -> state_restored -> runtime_started -> audit_verified
      -> event_recovery_ready -> traffic_shifted -> service_verified
      -> active_recovery -> failback_ready -> failing_back
      -> primary_verified -> closed
```

`halted` is terminal for that plan revision. Any transition from `activating` through
`primary_verified` may halt when a stop condition fires. Recovery continues only through a new
revision and approval, never by relabeling the halted record.

### Activation sequence

1. **Confirm the incident and plan:** bind the outage start, plan revision, objectives, authority,
   and fresh evidence. A drill uses the same sequence but cannot receive production traffic.
2. **Fence the primary:** engage the kill switch, revoke or isolate the old executor path, and
   acquire a monotonically increasing recovery epoch. Secondary execution stays disabled until
   the fence is independently observed. Operator HTTP `202` is only typed-command publication;
   the recovery plan requires an independent readback of Var's exact engaged state revision and
   matching request id before allocating the epoch.
3. **Prepare dependencies:** validate Terraform state and image digest, provision or verify the
   recovery network, identities, private DNS, RBAC, Key Vault strategy, Event Hubs namespace, and
   observability path.
4. **Restore state:** restore PostgreSQL and immutable artifacts, then run schema, hash-chain,
   integrity, retention, and application smoke checks. A restore that cannot be verified halts.
5. **Start without authority:** start the runtime in recovery mode with consumers and privileged
   execution disabled. Readiness must prove state, event bus, identity, catalog, and audit writer.
6. **Verify audit replay:** replay restored decisions in judge-only mode. Replay never invokes an
   executor and must stop at the declared checkpoint without a hash or schema gap.
7. **Recover events:** select the declared event source and bounded time window. Preserve causal
   and per-resource ordering, retain original idempotency keys, and send ambiguity to human review.
8. **Shift authority and traffic:** enable the recovery epoch, consumers, and required routes only
   after canary and capacity checks pass. The stale epoch must remain unable to write.
9. **Verify service:** measure RPO and RTO, compare them with the approved objectives, confirm the
   impact scope, and record residual gaps. An objective breach is a failed recovery exercise.

## Event recovery contract

DLQ replay is not a complete regional recovery strategy. The recovery plan records:

- the authoritative source for events that were not committed before the outage;
- start and end timestamps, partition or causal keys, and the last durable audit checkpoint;
- the expected gap between the source and recovered audit state;
- original event ids and idempotency keys;
- ordering and deduplication validation before publication;
- the disposition of stale, malformed, missing, or conflicting records;
- completion evidence showing every accepted event reached a terminal audited outcome.

If the source cannot prove completeness, FDAI records the gap and holds affected actions for human
review. It never invents offsets, silently starts at the end, or treats an empty secondary topic as
successful recovery.

## Restore drill of the FDAI database

A backup is proof of nothing until it was restored. This drill answers one question for a single
installation: can its own database be brought back, and how long does that take? It is smaller than a
regional failover and needs no second region.

**Checked without cost (implemented).** The health check of the Console has an area **Backup and
restore**. For Azure Database for PostgreSQL, Core reads the retention, the earliest restore time, and the
newest complete backup every hour with the read permission it already has. A database inside the
installation has no automatic backup, so the check asks for a copy outside it every month, from the
second week on. An Owner records each copy and each drill. A failed drill stays visible until a later one
succeeds. "No restore was tried yet" is stated but isn't a fault. Core and the Console never start a
backup or a restore.

**The drill itself (implemented).** The update page of the Lifecycle Hub offers a restore drill for a chosen
installation. A person sees the cost of an hour, the usual time, and the name of the temporary server first,
and starts every run. There is no schedule, because each run creates a paid server.

1. **Refuse early.** The database runs inside the installation, isn't running, has no backup yet, or has no
   private address: stop before anything is created.
2. **Restore beside the used server.** Azure restores its backup of ten minutes ago into a temporary server
   with its own name and a private endpoint. Its public access is closed before anything connects.
3. **Compare without writing.** A job inside the installation reads every table of the temporary server to its
   end and compares the tables with the used database. A missing table fails the drill, and a table that is
   empty only in the backup is named. The used database is opened for reading only.
4. **Delete and prove it.** The temporary server and its endpoint are deleted by the exact names that this run
   wrote down before it created them. This also happens after a failure, after a person stopped the run, and
   when the Hub ends. If the computer stops, the Hub deletes the server when it runs again, tries again every
   10 minutes, and shows the server until Azure confirms that it is gone.
5. **Record.** The page shows the restored time, the duration, and the counts. The Hub keeps the log and an
   audit entry. The Owner enters the result in the Console, because the Hub has no access to it.

The used database keeps its address, its data, and its connections in every step. The drill has no mode
that switches FDAI over to the restored server. The same drill runs in a terminal with
`fdai-hub update-console --resource-group <name> --restore-drill plan`, then `run`. `clean` deletes what an
interrupted drill of that computer left.

Recommended: one drill after the installation, then one every six months. Core and the Console need no new
permission, because the Hub operator already has the right to create a server.

## Failback contract

Failback is a new governed recovery, not the reverse of failover commands.

1. Treat the active recovery region as the current source of truth.
2. Create a new plan revision when any target, objective, or procedure changes. Record a separate
   failback approval, then allocate a new epoch when `failing_back` starts.
3. Rebuild or resynchronize state from the active source. Never restart the stale primary store.
4. Validate identities, network, image digest, state integrity, event checkpoint, and capacity.
5. Fence the active recovery epoch before shifting consumers or privileged execution.
6. Shift traffic, run canary and smoke checks, and retain rollback to the prior active region until
   the verification window closes.
7. Re-establish the selected recovery profile and close only after cleanup and evidence retention.

## Evidence and promotion

Each activation and drill stores sanitized, immutable evidence:

- plan id and revision, recovery epoch, trigger, outage window, actor and approval references;
- approved and achieved RPO/RTO with measurement timestamps;
- primary-fence receipt and proof that the stale epoch could not write;
- Terraform plan digest, image digest, configuration digest, and provider versions;
- database restore point, integrity report, audit checkpoint and hash-chain result;
- event source, bounded replay window, counts, gaps, duplicates, and terminal outcomes;
- identity, RBAC, private DNS, secret, event-bus, readiness, canary, and capacity results;
- traffic shift, rollback or failback receipts, cleanup result, and residual risks.

Production remains blocked until the reliability owner approves numeric objectives and a complete
isolated restore plus regional failover/failback drill meets them. Three shadow or dry-run plans do
not substitute for one substrate-backed exercise.

## Implementation boundaries

- `core/` owns immutable plan validation, legal transitions, and the
  `RecoveryOutcomeMeasurement` contract. The measurement can pass only when it matches the plan id,
  plan revision, and active recovery epoch, follows causal time order, comes from the independent observation
  lane, verifies data integrity, and meets the plan's approved RPO/RTO. It does not call Azure.
- The durable coordinator verifies approval authenticity, expected revision/state, monotonic
   transition time, and compare-and-set ownership before it atomically persists the plan projection
   and audit row through `StateStore`. Exact redelivery returns the committed record; changed
   evidence is a conflict because the idempotency digest commits to evidence, approval, and epoch.
- The regional action Protocol owns sanitized shadow requests and receipts for provisioning,
   fencing, bounded event replay, traffic shift, and failback.
- The pure shadow orchestrator owns action ordering and halt decisions. It does not persist state,
   verify approvals, acquire execution identity, or apply provider effects.
- A future Azure adapter implements the governed effect path through managed identity, logical
   target locking, audit lifecycle, rollback, and independent effect verification.
- Terraform renders the selected profile; deployment values remain outside upstream source.
- The Process journal and append-only audit chain are the durable transition authority.
- The console is read-only and reports unavailable or recovering state without enabling actions.

## Related docs

| To learn about | Read |
|----------------|------|
| Delivery status and remaining work | [Implementation ledger](../../roadmap-implementation/deployment/control-plane-disaster-recovery.md) |
| Regional failover and failback procedure | [Control-plane failover runbook](../../runbooks/control-plane-failover.md) |
| Single-region deployment and release rollback | [Deployment](deployment.md) |
| Scheduled workload DR and database restore drills | [Phase 3 integrated loop](../phases/phase-3-integrated-loop.md) |
| Runtime startup and readiness gates | [Startup and lifecycle](../operations/startup-and-lifecycle.md) |
| Operational signals and runbook requirements | [Operating and verification](../operations/operating-and-verification.md) |
| Production architecture approval evidence | [Architecture Review Board packet](../architecture/architecture-review-board.md) |
