# Diagnose database storage growth

> **The tools changed.** FDAI moved from Python to Rust ([ADR-0005](../roadmap/architecture/decisions/0005-pure-rust-runtime-cutover.md)). The earlier
> Python tools are only in the [Git history](https://github.com/dotnetpower/fdai/tree/68d2b06b9568f35a92428a00fd1daf81e3261053/_archive/python). A step without a present command says so.

Use aggregate PostgreSQL measurements to distinguish useful retained evidence from avoidable
storage and query costs. Table count alone does not establish wasted capacity.

> Scope: the commands on this page accept only the loopback development database on port 5432.
> Database tests use the separate validation cluster on port 5433. Nothing here authorizes
> production deletion, remote database access, or removal of audit and inventory evidence.

## What this guide covers

Inspect storage, apply approved disposable-state retention, and verify changes without confusing
logical deletion with physical disk reclamation. Preserve observation times, principal isolation,
rollback data, and deployment-owned retention policies.

## Measure before changing storage

With the existing local environment configured, run:

> **You can't run this step now.** It used the Python tool [`report-database-growth.py`](https://github.com/dotnetpower/fdai/blob/68d2b06b9568f35a92428a00fd1daf81e3261053/_archive/python/scripts/deployment/local/report-database-growth.py), which the move to
> Rust removed. No present command does the same.

The report separates heap, indexes, and TOAST, PostgreSQL's out-of-line value storage. Live and
dead row counts are estimates. Index scan counts apply only since the reported statistics reset;
zero scans alone never justify dropping a unique, primary, or otherwise required index.

Omit `--no-sample` to save aggregate relation sizes for the next growth comparison. A changed
database or relation identity starts a new baseline. Samples contain metadata, not row contents
or connection values. Per-relation growth is reported in bytes per hour.

`--details` adds finite-time aggregate reads of binary payloads, expired cache rows, detached
legacy cache rows, and recorded retention policies. A partitioned parent's own size is not the
sum of its partitions; use the leaf-relation breakdown for physical capacity.
Missing tables are reported as `not_installed`. Insufficient read permission is explicit, sets
`details_complete` to false, and returns exit code 2 rather than presenting a missing measurement
as zero. The report never grants itself additional database privileges.

The detailed report also groups tracked state by fixed repository-owned families: Heimdall
episodes/readiness/publications, Saga recovery, baseline results/completions, control-loop
measurements, inventory, ontology, and Operator projections. Unknown keys appear only as `other`.
It reports stored-value bytes and the largest value without exposing keys, identifiers, or payloads.
These value sizes exclude heap/index/TOAST overhead and are not estimates of reclaimable disk.

Database insert/update/delete counters are cumulative since their statistics reset, not per-family
WAL attribution. I/O timing can be zero when `track_io_timing` is disabled; the report marks that
prerequisite rather than interpreting zero as free I/O. Capture runtime readiness and DB identity
with every comparison: a stopped process or a recreated database invalidates a normal-load trend.

## Bound disposable state by rows and bytes

The existing prefix-specific newest-N windows remain the minimum retained generations. Preview
their value storage and a proposed byte budget:

> **You can't run this step now.** It used the Python tool [`compact-local-database.py`](https://github.com/dotnetpower/fdai/blob/68d2b06b9568f35a92428a00fd1daf81e3261053/_archive/python/scripts/deployment/local/compact-local-database.py), which the move to
> Rust removed. No present command does the same.

The example budget is 64 MiB per supported prefix, not a product default. Value storage bytes
measure stored JSONB values; they exclude heap, indexes, TOAST page overhead, and free space.
The physical report remains authoritative for total disk capacity.

If a required newest-N window exceeds the budget, the command reports `blocked`, exits with
code 2, and performs no deletion. It never shrinks the required evidence window to fit.
After explicit local maintenance approval, add `--apply` to prune only the supported disposable
prefixes. Cleanup uses bounded transactions and rechecks both remaining rows and the byte budget
after concurrent writes. A remaining row backlog is explicit even when no byte budget was selected.
A later failure may leave earlier safe batches committed; retry only after reviewing the failure.

## Vacuum without an implicit rewrite

`--apply --vacuum` runs ordinary `VACUUM (ANALYZE)`. It makes deleted space reusable but does not
promise a smaller filesystem allocation. Schema migrations configure the high-churn `state_kv`
autovacuum and TOAST thresholds, so tuning does not depend on running a manual rewrite.

`--apply --vacuum-full` explicitly requests a table rewrite. It needs a maintenance window,
additional temporary disk space, and an exclusive table lock. Both paths retain connection,
statement, and lock deadlines.

## Diagnose checkpoint amplification

The fixed families `heimdall_buckets`, `saga_audit_checkpoint`, and
`saga_verdict_aggregate` separate recovery overhead from canonical history. A small latest
value does not rule out repeated large checkpoint rewrites or accumulated dead tuples.
Heimdall uses 64 fixed reference buckets with radix-16 subpages for oversized leaves
(`bucket_node_format=radix16-v1`). Leaf, branch and large-value fragment writes stay below
5,000 JSON bytes; smaller writes can increase row and write counts. Stop older writers before
paged-node cutover. The new reader accepts unpaged v2 buckets, but old readers do not support
paged nodes. Use a reviewed compatible checkpoint restore, not code rollback alone.
PostgreSQL Saga uses a compact v3 head with indexed
canonical-ancestor recovery. Canonical audit rows remain intact, and restart restores the
same bounded 512-entry view rather than only the last entry.
The generated audit-header column adds per-record metadata storage. Include that column and its
index when comparing total audit size; a smaller checkpoint alone does not measure total cost.
Schemas without the ready header/index keep v2 writes. The header projection avoids loading raw
historical payloads during recovery and keeps the existing 512 KiB metadata-window admission.

Stop all old writers before compact-head cutover. Older readers cannot use v3 checkpoints.
Code rollback alone is insufficient: use a separately reviewed compatible checkpoint restore
while writers are stopped. Never remove canonical audit rows to make recovery or capacity pass.

Core-role checkpoint PostgreSQL suites require an isolated port-5433 validation database with all
five service migration branches prepared. Set `FDAI_SERVICE_MIGRATIONS_READY=1` only after that
preparation; the flag does not apply migrations. CI runs both suites explicitly in its service-owned
database step, not against the legacy-only schema.

## Reclaim superseded Heimdall checkpoint rows

Heimdall's sensing checkpoint is copy-on-write: each changed node, manifest, and episode is a new
`state_kv` row and the root points only at the newest ones. The fixed families `heimdall_versions`,
`heimdall_manifests`, and `heimdall_episodes` in the detailed report show how much superseded
recovery state has accumulated. The report also lists the largest `audit_families` by rows and entry
bytes so repeated events are visible next to the checkpoint state.

The running Heimdall reclaims these rows during its maintenance tick, in bounded batches. A row is
deleted only when the acknowledged versioned checkpoint cannot reach it, it has not been written
for one hour, the stored root still equals the one in memory, and the checkpoint writer is idle.
A legacy layout, an unverifiable root, or a store without age-bounded key reads is never reclaimed.

To clear an existing backlog without waiting for maintenance ticks, preview and then apply the
same rule from outside the service. The preview reports reclaimable rows and value bytes per prefix:

> **You can't run this step now.** It used the Python tool [`compact-local-database.py`](https://github.com/dotnetpower/fdai/blob/68d2b06b9568f35a92428a00fd1daf81e3261053/_archive/python/scripts/deployment/local/compact-local-database.py), which the move to
> Rust removed. No present command does the same.

The command traverses the stored root exactly as recovery does. If the root, manifest, or any
referenced node cannot be read, it reports `unverifiable` and deletes nothing. Ordinary vacuum makes
the space reusable; use `--vacuum-full` only in a maintenance window as described above. Canonical
audit rows are never touched by this cleanup.

## Bound repeated inventory observations

Every promoted inventory generation is a complete observation, and each Resource used to produce a
new `inventory.resource_observed` event even when nothing about it had changed. Each event then
cost several audit rows and Heimdall checkpoint rows. The Inventory Job now omits Resources whose
type, provider reference, property digest, and property-freshness metadata equal the previous fully
delivered generation. The collection timestamp alone does not count as a change.

A full delivery of every Resource still happens when the previous generation was not fully delivered,
no full delivery is on record, or the interval elapsed. Set
`FDAI_INVENTORY_CONFIGURATION_FULL_REDELIVERY_SECONDS` to an integer from 0 to 604800 seconds. The
default is 21600 (six hours), and `0` disables omission so every generation sends every Resource.
Event identity, shape, and observation mode (`shadow-mode`) authority do not change; rule evaluation of a changed Resource
is unaffected, and the Forseti baseline evaluation still covers the complete generation.

Heimdall also stops tracking a full-reconciliation observation that Huginn correlated only to its own
generation-scoped key, because such an episode can never gather a second event. Observations with an
explicit shared correlation identifier are still tracked.

## Coordinate runtime cutover for inventory shared storage

Before applying the three storage-efficiency migrations
(`20261030_core_cache_storage_efficiency`, `20261030_core_inventory_storage_efficiency`, and
`20261030_core_state_storage_efficiency` in `migrations/services/`) on an existing runtime schema, stop all `fdai-core-service` and
`fdai-inventory-job` readers and writers so no active snapshot or observation writer holds relation
locks during cutover. Verify that no non-self sessions hold locks on the target schema, apply the
migrations in the order of `migrations/0000_execution_order.json`, and verify the recorded versions
before resuming writers. The SQL migrations have no downgrade; restore a backup instead.

Measure existing-row conversion (`inventory_snapshot_resource_row` vs deduplicated
`inventory_snapshot_properties` bodies and retained append-only
`inventory_observation_snapshot_member_legacy` rows) separately from prospective unchanged-generation
deduplication (`inventory_observation_snapshot_set`, `inventory_observation_snapshot_page`, and
`inventory_observation_snapshot_binding`). Verify least-privilege orphan cleanup under `SET LOCAL ROLE
fdai_core` (`has_table_privilege(..., 'inventory_snapshot_properties', 'UPDATE') = false`), measure
binary payload and legacy cache relations (`conversation_image`, `trusted_artifact`, `t2_cache`,
`t2_cache_legacy_default`), and certify hash-chained `audit_log` archive, active-incident hold
exclusion, and restore verification before pruning archived rows. To rehearse these invariants on the
isolated port-5433 validation cluster (validation-only; does not authorize runtime deployment), an
earlier version of this page used a script:

> **You can't run this step now.** It used the Python tool [`rehearse_inventory_shared_storage_cutover.py`](https://github.com/dotnetpower/fdai/blob/68d2b06b9568f35a92428a00fd1daf81e3261053/_archive/python/scripts/deployment/local/rehearse_inventory_shared_storage_cutover.py), which the move to
> Rust removed. No present command does the same.

## Keep ingress dedup small and archive cold audit rows

Huginn's ingress dedup shards used to retain every completed key, so each ingress event rewrote
a shard row of roughly 225 KB several times. The shards now keep only in-flight claims; the
terminal receipt is the completed-key fence and is pruned every few hundred completions. A shard
written by the older layout is compacted once on first touch: its completed entries gain terminal
receipts before they leave the shard, so the duplicate fence never narrows. The receipt window is
four dedup windows, which is wider than the shard window it replaces.

Completion first validates request identity, claim ownership, and required publication legs,
then commits the completed shard entry through revision-fenced compare-and-swap. Only that
acknowledged checkpoint can produce a terminal receipt. Interrupted receipt writes recover
from the completed entry; rejected or contended completion never creates a success fence.

The local Postgres
container uses `wal_compression=zstd`, `max_wal_size=512MB`, and a 256 MB `/dev/shm`, which
also lets parallel `VACUUM` run.

> **Not built in the Rust version (2026-12-27).** No program moves old rows out of `audit_log`, limits
> the number of resolved `hil_park:` rows, or warns when the database grows. These tables grow until a
> person acts. The earlier tools are only in the Git history:
> [`compact-local-database.py`](https://github.com/dotnetpower/fdai/blob/68d2b06b9568f35a92428a00fd1daf81e3261053/_archive/python/scripts/deployment/local/compact-local-database.py),
> [`archive-audit-segments.py`](https://github.com/dotnetpower/fdai/blob/68d2b06b9568f35a92428a00fd1daf81e3261053/_archive/python/scripts/deployment/local/archive-audit-segments.py), and
> [`report-database-growth.py`](https://github.com/dotnetpower/fdai/blob/68d2b06b9568f35a92428a00fd1daf81e3261053/_archive/python/scripts/deployment/local/report-database-growth.py).

## Lifecycle-governed audit retention vs. record aggregation

A future tool must keep these rules:

- **Retention doesn't follow a size limit.** Generation counts, reachability, completion status, and
  a verified archive decide what can go.
- **Archive before delete.** Write the old rows to an archive, check the hash chain of the archive, and
  record its last hash in the database. Only then delete the rows, so the remaining chain can still be
  checked from that hash. Keep the newest rows and the rows of incidents.
- **No aggregation of `abstain`, `risk_gate`, RCA, or Saga ingress records.** Each is an individual
  decision record, so replacing it with a count weakens replay.
- **Never delete publication records** such as `analyzer-publication:` rows. Deleting one could
  publish a record again that the broker already holds.

Don't delete rows of `audit_log` by hand: that breaks the hash chain.

## Explicitly recreate a disposable development database

Ordinary preparation and `--check` preserve the existing database regardless of its byte size.
After reviewing backup and history requirements, stopping all local writers, and explicitly
accepting data loss, use:

> **You can't run this step now.** It used the tool [`prepare-console-state.sh`](https://github.com/dotnetpower/fdai/blob/68d2b06b9568f35a92428a00fd1daf81e3261053/_archive/python/scripts/deployment/local/prepare-console-state.sh), which the move to
> Rust removed. No present command does the same.

This mode archives and verifies every audit row and then recreates the selected loopback `fdai`
runtime database.
It preserves the active-connection guard, paired broker-reset marker, bounded private registration
preservation, and all five service migration branches. Missing size/connection accounting refuses
recreation. It does not terminate connections, select another database, change identity, or delete
unrelated Docker data. Tests still use the isolated port-5433 cluster, never this runtime database.

Rebuild size is not a storage-efficiency benchmark. Record initial schema, first complete inventory,
and matched steady workload separately. Complete authoritative initial inventory preparation before
starting the ordinary managed stack on an empty generation.

## Preserve contracts while optimizing queries

- State pages select and sort keys before fetching JSON bodies and obtain totals and page rows
  from one SQL snapshot. The existing offset API and exact totals remain compatible.
- Conversation lists aggregate only narrow key/time records, then fetch the first question and
  latest turn from their selected rows. Equal timestamps use stable key ordering. Principal
  scope, legacy conversation precedence, and cursor behavior are unchanged.
- Identical state writes already reuse the existing TOAST value while refreshing recency.
  Removing that timestamp update would change retention semantics. The regression test also
  preserves numeric representations such as `1` and `1.0`.

## Decisions that still need deployment evidence

The storage review has the following dispositions. Local implementation is not a completed
production migration or a claim that the running database is smaller.

| # | Review observation | Handling |
|---|----------------|----------|
| 1 | Repeated generation membership | Share immutable member/freshness pages and retain exact per-generation bindings without a replay chain. |
| 2 | Repeated snapshot properties | Share immutable staging bodies, preserve per-row observation metadata, and collect only unreferenced staging bodies. |
| 3 | Indefinite default retention | Preserve `retain` until the deployment supplies an approved policy and the existing archive/restore certification. |
| 4 | Expired rows in protected cache catalogs | Bounded expiry cleanup preserves active/rollback catalog bindings and immutable receipts. |
| 5 | Duplicate effective cache keys | Enforce exact-key uniqueness and preserve the reader's expiry/creation winner ordering. |
| 6 | Identical tracked-state writes | Withdraw unconditional no-op writes: existing TOAST reuse, timestamp refresh, and numeric-representation contracts are required. |
| 7 | Row-only capacity bounds | Add explicit byte-budget preview and refusal without shrinking required newest-N windows. |
| 8 | Generic JSON search | Add a selective principal/session index for the known hot conversation query; arbitrary JSON fields still need measured query-specific design. |
| 9 | Offset pages with exact counts | Sort keys before loading bodies and obtain count/page from one snapshot. Preserve the existing offset API rather than silently changing it to cursors. |
| 10 | Full utterance aggregation | Select first/last rows from narrow key/time records instead of building utterance arrays. |
| 11 | Unbounded retention deletion | Use 1,000-row transactions under one deadline and protect concurrently rewritten row versions. |
| 12 | Detached legacy cache | Measure retained data; retirement still requires a named approved rollback horizon and recovery evidence. |
| 13 | Binary bodies in PostgreSQL | Measure payload bytes; offload still requires selected storage, measured benefit, integrity/authorization parity, and rollback. |
| 14 | Manual-only vacuum tuning | Configure state/TOAST vacuum in a migration and separate ordinary vacuum from explicit full rewrites. |
| 15 | Undifferentiated growth reporting | Report heap/index/TOAST, estimated dead rows, relation growth, index usage, and explicit unavailable detail measurements. |

| Decision | Required evidence before applying it |
|----------|--------------------------------------|
| Finite inventory retention | Exact fact families, purpose, hot/warm/archive periods, applicable holds, verified restore coverage, and the existing non-shadow certification. Repository `retain` defaults remain unchanged. |
| Retire detached legacy cache data | Measured remaining data, an approved rollback horizon, exact maintenance scope, and tested recovery. Do not treat an upgrade as deletion permission. |
| Move binary payloads outside PostgreSQL | Measured payload/backup/replication cost, an independently selected storage backend, authorization and expiry parity, content/signature verification, atomic retrieval, and tested rollback. |

These are not completed data migrations. Reporting their costs is safe; silently inventing
retention periods, disabling immutable guards, or selecting a Blob account is not.

## Validate on the isolated database

> **You can't run this step now.** It used the Python tool [`test_database_storage_efficiency.py`](https://github.com/dotnetpower/fdai/blob/68d2b06b9568f35a92428a00fd1daf81e3261053/_archive/python/tests/integration/services/test_database_storage_efficiency.py), which the move to
> Rust removed. No present command does the same.

The focused checks verify multi-batch deletion bounds, filtered and escaped prefixes, exact empty
and offset-page totals, principal isolation, first/last timestamp ties, and conversation cursors.
Passing local checks does not prove production savings or a completed deployment.

## Related docs

| To learn about | Read |
|----------------|------|
| Inventory evidence and retention | [Continuous operational instance graph](../roadmap/architecture/continuous-operational-instance-graph.md) |
| Cache storage ownership | [Rule lookup ontology storage](../roadmap/architecture/rule-lookup-ontology-storage.md) |
