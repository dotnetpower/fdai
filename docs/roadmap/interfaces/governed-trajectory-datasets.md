---
title: Governed Trajectory Datasets
---

# Governed Trajectory Datasets

This page is the design for joining recorded steps of FDAI's work into versioned datasets for an offline
quality review. A dataset keeps failures and names its sources, and it leaves out hidden reasoning,
credentials, and unlimited content.

> **Current state (checked 2026-12-27):** Not built in the Rust version. Only two database migrations
> remain. No code builds, exports, checks, or deletes a dataset, no route lists one, and `fdaictl` has no
> `trajectory` command. Everything below is a design.

> Exporting a dataset is an evidence operation. It never trains a model or promotes a capability.

The removed Python implementation is described in
[the version before the Rust correction](https://github.com/dotnetpower/fdai/blob/236701bc117adc5858dcdcfc376e782ce4c2abbe/docs/roadmap/interfaces/governed-trajectory-datasets.md).

## Design at a glance

The export path authorizes the principal, purpose, and access scope before any source provider is
called. It then joins immutable source snapshots in canonical order, scans every projected record,
streams deterministic JSONL, and publishes the data file and manifest only after both complete.

![Design at a glance. The main stages are Purpose + access scope, Authorize, Immutable source snapshots, Canonical join + projection, Secret, identifier, injection scan, JSONL + checksums + manifest, Quarantine metadata, Offline validate + replay check, Human review, Norns aggregate intake.](../../diagrams/generated/fdai-roadmap-interfaces-governed-trajectory-datasets-01.en.svg)

## Stable envelope

Schema version `1.0` is the current write version. A reader accepts only versions explicitly
listed by `TrajectoryVersionPolicy`; readable versions share the current major version. Writers
always emit the current version, and offline validation rejects an unsupported manifest or record.

Each `TrajectoryEnvelope` contains:

| Field group | Required data |
|-------------|---------------|
| Identity | Schema version, trajectory id, trace id, correlation id |
| Time | Timezone-aware start and completion timestamps |
| Runtime | Environment, evidence profile, model capability id |
| Access | Principal-scope SHA-256 digest, never a credential or token |
| Completion | One of `completed`, `failed`, `cancelled`, `timed_out`, `abstained`, `ambiguous` |
| Governance | Purpose, retention, deletion due date, legal-hold state and reference |
| Redaction | Redaction-policy version used for projection |
| Provenance | Sorted immutable source record ids and SHA-256 digests |
| Observations | Contiguous zero-based steps and catalog-shaped tool statistics |

The final step is always one `terminal_outcome` whose value matches `completion_status`. Failed,
cancelled, timed-out, abstained, and ambiguous runs remain first-class records; export never drops
them to improve a success metric.

## Observable steps

The projection admits only these step kinds:

- `normalized_input_reference`
- `routing_decision`
- `assistant_output`
- `tool_request` and `tool_receipt`
- `action_request` and `action_receipt`
- `verifier_result` and `risk_result`
- `approval`
- `terminal_outcome`
- `rollback_state`

Each kind has its own byte cap from 4 KiB to 16 KiB. A source provider returns a bounded excerpt or
reference, not a raw record body. Recursive payload validation blocks hidden reasoning,
chain-of-thought, raw prompts, credentials, tokens, authorization headers, unrestricted tool
output, raw cloud payloads, and attachments. Non-JSON values and oversized excerpts fail closed.

Tool statistics are generated from the complete server-owned tool catalog. Every catalog tool
gets one lexically ordered column, including tools with zero requests, so columns do not shift
between batches. An observed tool absent from the catalog blocks projection.

## Source providers and authorization

Audit records, conversations, tools, approvals, and final outcomes each have their own read-only source,
which returns a fixed snapshot with a digest. The join never becomes another system of record.

Authorization comes first. The person, the scope, and the purpose are checked together, and no source is
read when that combination isn't allowed. Filters for time, vertical, action type, tier, outcome, and
evidence profile are applied on the server.

## Deterministic export

The export writes one JSON record per line with sorted keys and a checksum, and a separate manifest with
the dataset id, schema version, purpose, scope digest, counts, and checksums. The files get their final
names only when both are complete; an error, a cancellation, or an empty dataset leaves nothing behind.

A dataset is quarantined when a record may contain a secret, a real identifier, a resource id, an email
address, or a prompt-injection marker. The quarantine record keeps only the finding code and the record's
identity, never the matched value.

## Offline validation and replay

`validate_export` runs without network or cloud credentials. It rejects:

- missing, empty, malformed, or unsupported-version exports
- record, dataset, or manifest checksum mismatches
- record and outcome counts that disagree with the manifest
- non-contiguous step order or multiple/missing terminal outcomes
- non-canonical trajectory ordering or duplicate trajectory identities
- a step whose source digest is absent from the envelope source map
- payloads incompatible with the current redaction and excerpt policy

`replay_check` is judge-only. It verifies mapping and order and never invokes a tool, action,
training job, promotion, or executor.

## Retention and legal hold

`migrations/alembic/0050_20260720_0048_trajectory_dataset.sql` and
`migrations/alembic/0086_20260814_0084_trajectory_deletion_claim.sql` hold dataset details, quarantine
codes, and the state of a deletion, but no exported content. No Rust code uses them.

A deletion first claims the record. The claim fails under a legal hold and prevents a new hold while the
file is being deleted. After a crash, the same claim continues. A record becomes `deleted` only when the
file is really gone. Exported files belong to the runtime and are never committed to this repository.

## Administrative surfaces

The design has two GET routes for Owners, `/admin/trajectory-datasets` and
`/admin/trajectory-datasets/{dataset_id}`. Purpose and scope are required, a scope that isn't allowed looks
like a missing dataset, and answers leave out storage paths. An offline command would run the checks
above without a network. Neither exists.

## Norns boundary

Norns would accept only a reviewed summary: the review receipt, the manifest checksum, and counts. It
never gets the records themselves, and a summary alone creates no candidate.

## Code and tests

| Responsibility | Present file |
|----------------|--------------|
| Dataset details and deletion state | `migrations/alembic/0050_20260720_0048_trajectory_dataset.sql`; `migrations/alembic/0086_20260814_0084_trajectory_deletion_claim.sql` |
| Envelope, sources, export, validation, routes, command, tests | Not built |

## Related docs

| To learn about | Read |
|----------------|------|
| Delivery status and remaining work | [Implementation ledger](../../roadmap-implementation/interfaces/governed-trajectory-datasets.md) |
| Module and DI boundaries | [Project structure](../architecture/project-structure.md) |
| Read-only operator surfaces | [Operator console](operator-console.md) |
| Norns role and permissions | [Agent pantheon](../agents/agent-pantheon.md) |
| Audit and identity controls | [Security and identity](../architecture/security-and-identity.md) |
