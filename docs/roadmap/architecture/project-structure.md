---
title: Project Structure
---
# Project Structure

FDAI is a headless control plane with a thin console and chat channels, not one web application. This
document defines the parts of the repository, which part may depend on which, how the control loop is
wired, and how configuration reaches a service.

> **Physical layout:** [Multi-Service Repository Layout](multi-service-repository-layout.md) lists
> each package, and [Code Map](code-map.md) lists the modules. This document owns the rules between them.

## Design at a glance

| Part | Path | Owns |
|------|------|------|
| Core crates | [`crates/core/`](../../../crates/core) | Decisions without I/O: the 15 agents and the domain logic. |
| Contracts | [`crates/contracts/`](../../../crates/contracts) | Versioned wire types, runtime settings, and diagnostics. |
| Ports | [`crates/ports/fdai-ports/`](../../../crates/ports/fdai-ports) | Provider-neutral traits. |
| Adapters | [`crates/adapters/`](../../../crates/adapters) | PostgreSQL, Kafka, cloud, HTTP, and document I/O. |
| Backend services | [`services_rs/`](../../../services_rs) | Six independently deployable processes. |
| Console | [`console_rs/`](../../../console_rs) | Server-rendered operator screens and read models. |
| Lifecycle | [`lifecycle_rs/`](../../../lifecycle_rs) | Release Hub, Lifecycle Hub, manager, and lifecycle agent. |
| Tools | [`tools_rs/`](../../../tools_rs) | Deployment command line, log analyzers, and repository checks. |
| Rules and policies | [`rule-catalog/`](../../../rule-catalog), [`policies/`](../../../policies) | YAML catalog and Rego policies. |
| Database and infrastructure | [`migrations/`](../../../migrations), [`infra/`](../../../infra), [`deploy_rs/`](../../../deploy_rs) | SQL, Terraform, and container images. |

The root [`Cargo.toml`](../../../Cargo.toml) is the only workspace manifest. It has 35 members and one
lock file. Workspace lints forbid `unsafe` code and deny `unwrap`, `expect`, and `panic`.
[ADR-0005](decisions/0005-pure-rust-runtime-cutover.md) records why the runtime is Rust.

## Module Boundaries

### Dependency direction

Dependencies point inward. A crate may use the crates in the last column and no others from this
repository. The document adapters `fdai-pdf-extract` and `fdai-table-vision` use none, and
`fdai-xlsx-export` uses only `fdai-contracts`. The report writer `fdai-report-studio` uses
`fdai-domain-core` and these two export adapters: `fdai-pdf-extract` and `fdai-xlsx-export`.

| Crate | May depend on |
|-------|---------------|
| `fdai-contracts`, `fdai-agents` | No other repository crate. |
| `fdai-diagnostics`, `fdai-domain-core` | `fdai-contracts`. |
| `fdai-ports` | `fdai-contracts`, `fdai-domain-core`. |
| `fdai-adapter-postgres`, `fdai-adapter-kafka` | `fdai-ports`. |
| `fdai-adapter-cloud` | `fdai-contracts`, `fdai-domain-core`, `fdai-ports`. |
| `fdai-http-runtime` | Contracts, core crates, and the adapters. |
| Services and console | Contracts, core crates, ports, adapters, and `fdai-http-runtime`. |

Three rules follow from this table:

- No service crate depends on another service crate. Services meet through versioned contracts,
  HTTP, and the database.
- Core crates stay free of I/O. `fdai-xtask` rejects `axum`, `reqwest`, `sqlx`, `rdkafka`, `azure_`,
  `tokio`, `std::net`, and `std::process::Command` in every crate under `crates/core/`.
- Provider details stay in adapters. A core crate sees neutral resource ids and types, never an SDK
  type.

### Core crates

| Crate | Owns |
|-------|------|
| [`fdai-agents`](../../../crates/core/fdai-agents) | The registry of exactly 15 agents, one owner for each topic, and pure decision functions such as judge, risk, safeguard, change, cost, and learn. |
| [`fdai-domain-core`](../../../crates/core/fdai-domain-core) | Ontology catalog and release, causal analysis, conversation grounding, change management, code security, and posture analysis. |

An agent never calls another agent. `spec.rs` in `fdai-agents` names the topics that an agent owns and
subscribes to, and the agent runtime delivers them.

### Backend services

| Service | Port | Owns |
|---------|------|------|
| [`core-control-plane`](../../../services_rs/core-control-plane) | 8014 | Agent runtime, observers, catalog synchronization, analysis, alerts, and licensing. |
| [`operator-service`](../../../services_rs/operator-service) | 8010 | Authenticated operator requests, chat, and Slack and Teams channels. |
| [`document-ingestion-api`](../../../services_rs/document-ingestion-api) | 8011 | Document intake. |
| [`document-processing-worker`](../../../services_rs/document-processing-worker) | 8012 | Document processing with local text recognition. |
| [`isolated-executor`](../../../services_rs/isolated-executor) | 8013 | Approved changes of customer resources. |
| [`system-knowledge-service`](../../../services_rs/system-knowledge-service) | 8016 | Knowledge about the product itself. |

Only `isolated-executor` declares `executor_authority` in its service descriptor. It uses its own
managed identity and checks the safeguards again, so a caller cannot approve its own change.

> **Known exceptions:** Two console flows change Azure themselves, without Thor and `isolated-executor`:
> [model provisioning](../../../console_rs/src/repos/model_provision_executor.rs) and the
> [private AKS observer installation](../../../console_rs/src/repos/private_aks_executor.rs). One Owner
> confirms the plan. The emergency stop applies to both, and a record is stored before each change.

### Console, lifecycle, and optional crates

- `console_rs/` builds `fdai-console-v1`. `console_rs/src/domains/` renders screens and
  `console_rs/src/repos/` reads the database and stores settings and requests.
- `lifecycle_rs/` manages FDAI's own installations. The lifecycle agent runs beside an installation
  and changes that installation only, never a customer workload. The components aren't application
  services, so they don't count toward the six above. See
  [`lifecycle/README.md`](../../../lifecycle/README.md).
- `extensions_rs/` holds four optional crates. Today each one exposes only a service descriptor and an
  empty router, and no other crate uses them.
- `benchmarks_rs/` and `crates/domain/evaluation-sdk/` hold benchmark harnesses. No service uses them.

## Repository Script Layout

Shell scripts under [`scripts/`](../../../scripts) are grouped by purpose: `agent`, `automation`,
`build`, `catalog`, `deployment`, `integrity`, `lib`, `operations`, `quality`, and `security`. Only
`README.md` and `verify.sh` stay at the root. Repository checks are Rust code in
[`tools_rs/fdai-xtask/`](../../../tools_rs/fdai-xtask), not scripts. See
[`scripts/README.md`](../../../scripts/README.md).

## Structural CI Gates

`fdai-xtask` runs in the Git hooks and in
[`ci.yml`](../../../.github/workflows/ci.yml). It enforces these structural rules:

| Rule | Limit |
|------|-------|
| Core isolation | No network, database, async runtime, or process use in `crates/core/`. |
| File size | At most 2,000 lines for each Rust file. Paths that contain `/generated/` are exempt. |
| Runtime language | No Python file, Python interpreter call, or embedded Python crate. |
| Real adapters | Every adapter crate depends on a real network or compute library. |
| Migrations | SQL files, manifest, and execution order agree. |
| Documents | Section links, translations, named paths, and public ids are valid. |

No gate checks the dependency table above as a whole. `cargo` rejects a cycle, and review rejects a new
edge in the wrong direction. To add a gate, write it as a function in `fdai-xtask`, call it from
`pre-push`, and add a test for a passing and a failing tree. Don't weaken a limit to make a change
pass.

## Customization via Dependency Injection

Provider-specific and customer-specific behavior enters through a seam, never through a condition in
a core crate. The seams are port traits, state objects built from settings, catalog files, and
infrastructure variables. A service composes its concrete objects in its own `main.rs`. There is no
shared container object.

[Project Structure Dependency Injection](project-structure-dependency-injection.md) lists the seams
that exist, their implementations, and the seams that are designed but not built.

## Control-Loop Wiring

![Control-Loop Wiring. The main stages are events, event-ingest / normalize + dedup, trust-router, t0-deterministic, t1-lightweight, t2-reasoning, quality-gate, risk-gate, executor, HIL approval / via chatops, no-op, delivery: gitops-pr / chatops.](../../diagrams/generated/fdai-roadmap-architecture-project-structure-01.en.svg)

The diagram shows the logical stages. In code, the agents own them, and
[`agent_runtime`](../../../services_rs/core-control-plane/src/agent_runtime/mod.rs) connects them
through an event log in PostgreSQL. No message broker carries agent events.

| Stage | Owner |
|-------|-------|
| Intake and deduplication | Huginn, fed by the inventory and log observers and by outside signals. |
| Detection and effect checks | Heimdall. |
| Judgment and risk | Forseti, with the risk table in [`risk-classification.yaml`](../../../rule-catalog/risk-classification.yaml). |
| Human approval and quorum | Var. |
| Starting a change | Thor, through `isolated-executor`. |
| Rollback | Vidar. |
| Audit chain | Saga. |

These rules hold for every path:

- **Replicas share the work.** The database locks a delivery, so any replica can take it. A handler
  commits its state and its events in one transaction.
- **Shadow comes first.** An action type stays in shadow mode, which only judges and records, until an
  operator promotes it to enforce mode.
- **The executor checks last.** It accepts an approval, an effect, or a rollback order only when the
  responsible agent published it. The approver and the executor must differ, and one approval covers
  one change.
- **Success needs an independent observation.** An executed action becomes `succeeded` only after
  Heimdall sees the effect. A missing effect starts a rollback, and an unmeasured one stays
  `unverified`.
- **An action without a provider adapter is recorded** and never reported as done.

## Configuration Model

- **No environment value is in source.** Customer, tenant, and environment values reach a service as
  environment variables, saved settings, or secret references.
- **One catalog describes the settings.**
  [`runtime-settings-catalog.json`](../../../config/runtime-settings-catalog.json) declares each
  variable, its class, its services, and whether a change needs a restart.
- **A saved value wins over the environment.** Operators save values in the console, and running
  services read them again every 30 seconds. `FDAI_SETTINGS_LOCKED` keeps a deployment value fixed.
- **Outbound stays off outside a deployment.** A saved value can't turn on alerts or model calls in a
  process that doesn't declare `FDAI_EXECUTION_VENUE=deployed`.
- **Secrets stay out of the database.** A deployment stores them in Key Vault, and a developer machine
  stores them in private files. Never write a secret to a log, an audit entry, or an error message.
- **A missing dependency fails toward safety.** The affected capability reports that it is unavailable
  and doesn't guess a result.

## Repository Conventions

- **Languages.** The runtime is Rust. Catalogs are YAML, policies are Rego, infrastructure is
  Terraform, and migrations are plain SQL.
- **Contracts are versioned.** A published schema version doesn't change. A new field ships as a new
  version that older readers can ignore.
- **Migrations are ordered.**
  [`0000_execution_order.json`](../../../migrations/0000_execution_order.json) defines the sequence, and
  an applied file is never edited.
- **Images are minimal.** [`Dockerfile.distroless`](../../../deploy_rs/Dockerfile.distroless) builds the
  service images. Local services start through `make`, as described in
  [`DEVELOPING.md`](../../../DEVELOPING.md).
- **Tests stay next to the code.** A change to a safety rule includes a test that shows the unsafe case
  is refused. A test of time-limited evidence uses a fixed clock.
- **Rule and policy changes** ship with a regression test and start in shadow mode.

## Related docs

| To learn about | Read |
|----------------|------|
| Physical service and package ownership | [Multi-Service Repository Layout](multi-service-repository-layout.md) |
| Modules by responsibility | [Code Map](code-map.md) |
| Seams and their implementations | [Project Structure Dependency Injection](project-structure-dependency-injection.md) |
| Runtime and tool choices | [Tech Stack](tech-stack.md) |
| Agent roles and boundaries | [Agent Pantheon](../agents/agent-pantheon.md) |
| Delivery status and remaining work | [Implementation ledger](../../roadmap-implementation/architecture/project-structure.md) |
