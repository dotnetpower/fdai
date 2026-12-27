---
title: Governed Execution Backends
---

# Governed Execution Backends

This page is the design for running an approved command or task in one of several isolated places, such as
a local sandbox, a virtual machine, or an Azure Container Apps job. The place only runs the work. It
never decides whether the work should run.

> **Current state (checked 2026-12-27):** Not built in the Rust version. There is no shared backend
> interface, no profile, and no coordinator. Only the two database tables remain. Approved changes run
> another way: Thor sends them to the isolated executor
> (`services_rs/isolated-executor/`), which calls Azure Resource Manager itself.

The removed Python implementation is described in
[the version before the Rust correction](https://github.com/dotnetpower/fdai/blob/236701bc117adc5858dcdcfc376e782ce4c2abbe/docs/roadmap/interfaces/execution-backends.md).

## Design at a glance

FDAI first validates the command or task, and then narrows its limits with a fixed profile that the
server owns. The backend gets only the narrowed request.

![Design at a glance. The main stages are Thor dispatch, Existing sandbox validation, No-widening profile intersection, Durable submission claim, ExecutionBackend, Status, receipt, cleanup.](../../diagrams/generated/fdai-roadmap-interfaces-execution-backends-01.en.svg)

## Authority boundary

| Concern | Owner | What a backend may do |
|---------|-------|-----------------------|
| Whether the action is allowed | Forseti and the risk rules | Nothing |
| Human approval | Var | Run only what is already approved |
| Sending the work | Thor | Record who sent it |
| Lock and size of the impact | The isolated executor | Nothing |
| Rollback | Vidar and the action's rollback contract | Report state, never choose a rollback |
| Audit | Saga and the audit store | Carry a reference |

A backend is a place behind the existing execution path, not a further path.

## Provider-neutral protocol

A backend would offer `plan`, `submit`, `status`, `cancel`, `collect_receipt`, `cleanup`,
`capabilities`, and `health`. Every request has an idempotency key, the digest of what runs, a stop
condition, an audit reference, a profile with its version, a region, and a scope. It has no field for a
credential.

## Server-owned profiles

A profile is fixed and versioned. It names the allowed commands or tasks, the workspace and network
mode, references to credentials, and the limits for time, output, CPU, memory, storage, and parallel
runs. A profile doesn't say that it is enabled or promoted; a separate setting selects it. Unknown
fields or ids stop the start.

## No-widening intersection

The profile must be a subset of what validation already allowed. Every limit must be equal or lower. A
request, a generated task, or a file can't add a command, credential, network path, region, or scope. An
attempt fails before anything is called.

## Durable lifecycle ledger

`migrations/alembic/0051_20260721_0049_execution_backend.sql` creates `execution_submission` and
`execution_submission_attempt`. No Rust code reads or writes them. The intended rules are:

- A repeated request returns the stored result and doesn't run again.
- When the answer to a start is lost, the state is `ambiguous`; it isn't repeated blindly.
- A timeout asks for cancellation. When the work finished first, that result stays.
- Cleanup runs only after a final state.

The isolated executor follows the same rules for its own changes, with its own records
(`services_rs/isolated-executor/src/store.rs`).

## Adapter behavior

None of these adapters exists in Rust.

### Bubblewrap local read

Runs an offline, read-only command without credentials on the local machine.

### Governed VM task

Runs a reviewed task on a virtual machine that opted in. The isolated executor already runs tasks through
Azure Run Command (`services_rs/isolated-executor/src/provider.rs`), but not through this interface.

### Azure Container Apps Job

Starts an existing job with a workload identity. The request can't choose an image, command, or
environment variable. Before and after the start, the adapter compares the image digest with the
profile. A start without an exact execution id is ambiguous and isn't repeated.

## Cost and failure posture

The server sets all limits, so a request can't raise the cost. An unclear submission or status is final
and needs a person. A backend that can't be reached is unavailable, not healthy.

## Shadow probes and promotion residual

A profile that isn't enabled may be asked for its health, capabilities, and a plan. It never submits
work. Before a promotion, an Azure backend needs live evidence for identity, reachability, image digest,
repeated start, timeout, and cost.

## Code map

| Responsibility | Present file |
|----------------|--------------|
| Ledger tables | `migrations/alembic/0051_20260721_0049_execution_backend.sql` |
| Present execution path: orchestration | `services_rs/core-control-plane/src/agent_runtime/agents/thor.rs` |
| Present execution path: safeguards and records | `services_rs/isolated-executor/src/executor_gateway.rs`; `services_rs/isolated-executor/src/store.rs` |
| Present execution path: Azure calls | `services_rs/isolated-executor/src/provider.rs` |
| Interface, profiles, coordinator, adapters | Not built |

## Related docs

| To learn about | Read |
|----------------|------|
| Delivery status and remaining work | [Implementation ledger](../../roadmap-implementation/interfaces/execution-backends.md) |
| Eligibility, risk, and executor paths | [Execution Model](../decisioning/execution-model.md) |
| Identity and rollback ownership | [Security and Identity](../architecture/security-and-identity.md) |
| Local and deployed parity | [Runtime Parity](../deployment/dev-and-deploy-parity.md) |
| Module and composition boundaries | [Project Structure](../architecture/project-structure.md) |
