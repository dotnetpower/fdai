---
title: Technology Stack
---
# Technology Stack

Choices favor **CSP-neutral, OSS-first** components so the control plane stays portable and
free of vendor lock-in. **Azure is the only implemented target** in this stack; any non-Azure
managed service listed as an alternative is **TBD** (see
[FDAI Core Principles](../../../.github/copilot-instructions.md#fdai-core-principles-must)).
Where a specific managed service is named, it is a **recommendation to confirm at adoption
time** (managed offerings and preview features change), not a hard dependency. This stack
realizes the topology in
[app-shape.instructions.md](../../../.github/instructions/app-shape.instructions.md) and must
satisfy the safety and code rules in
[coding-conventions.instructions.md](../../../.github/instructions/coding-conventions.instructions.md)
and the threat model in [security-and-identity.md](security-and-identity.md).
## How to Read This Document

- **Bold** entries are named managed services offered as recommendations; each is paired with a
  CSP-neutral or OSS fallback in the Alternatives column, and every one is subject to the
  confirm-at-adoption caveat above.
- Non-bold entries are OSS or language-level choices intended to be portable as-is.
- Anything Azure-specific sits **behind a provider adapter** so the core engine never imports a
  vendor SDK directly (see
  [project-structure.md](project-structure.md) for module boundaries).

## Selection Principles

- **CSP-neutral core**: policy in OPA/Rego, IaC in Terraform/OpenTofu, provider access behind
  adapters. Vendor SDK calls never appear in the core engine.
- **OSS-first**: prefer open, permissively licensed components (OPA, Checkov/tfsec/KICS/Trivy,
  kube-bench, OpenCost, Chaos Mesh) over vendor-locked equivalents.
- **Event-driven, scale-to-zero**: no always-on polling daemons.
- **Correctness over novelty**: the deterministic engine and audit store optimize for
  predictable behavior, testability, and observability rather than adopting new technology.
- **Two implementations behind one interface**: for every proprietary choice, keep a documented
  neutral substitute so a future non-Azure adapter is additive. Azure is the only implemented
  target today; other CSPs are TBD (see
  [FDAI Core Principles](../../../.github/copilot-instructions.md#fdai-core-principles-must)).

## Recommended Stack

| Concern | Recommendation | Rationale | Alternatives (neutral / OSS) |
|---------|----------------|-----------|------------------------------|
| Core engine runtime | **Rust (stable)** - 28-crate hexagonal Cargo workspace (`crates/`, `services_rs/`, `console_rs/`, `lifecycle_rs/`, `extensions_rs/`, `tools_rs/`, `benchmarks_rs/`) with **Axum 0.8 + Tokio + hyper-rustls + ring + serde** | compile-time memory safety, strict hexagonal core isolation (`crates/core/fdai-domain-core` I/O-free), `unsafe_code = "forbid"`, single distroless binary packaging, and unified workspace verification ([ADR-0005](decisions/0005-pure-rust-runtime-cutover.md), [OD-1](#od-1-core-runtime-language)) | Go, .NET, TypeScript (Node) - legacy Python 3.12 prototype archived read-only under `_archive/python/` |
| Policy engine | **OPA / Rego** | CSP-neutral policy-as-code; reused by T0 and the T2 verifier | Gatekeeper (K8s), Cloud Custodian |
| IaC | **Terraform** (Azure targeting, HCL) | resolves the OD; Terraform is the entry-command target (`terraform apply`) and renders the eight CSP-neutral contracts in [csp-neutrality.md](csp-neutrality.md); Bicep and OpenTofu remain compatible fallbacks | **OpenTofu** (MPL-2.0 fork) if a strictly OSS toolchain is required; Bicep for Azure-only convenience; Pulumi if a general-purpose language is preferred |
| Event bus | **Event Hubs** consumed **only via its Kafka endpoint on `:9093`** (Kafka wire protocol is the CSP-neutral contract - see [csp-neutrality.md](csp-neutrality.md#1-event-bus-contract---kafka-wire-protocol)) | one wire protocol serves every managed target (MSK, GCP Managed Kafka, Confluent, Redpanda), so a non-Azure adapter is a config swap | MSK Serverless / GCP Managed Kafka / Confluent / Redpanda / self-hosted Strimzi - non-Azure options are TBD |
| Event/message schema | JSON Schema (or CloudEvents envelope) in a versioned registry | typed, versioned event contracts; enables safe evolution and validation at ingress | Avro/Protobuf + Confluent-compatible registry |
| Dead-letter handling | Kafka **dead-letter topic** convention (e.g. `<topic>.dlq`) + a replay/redrive worker | no event is silently dropped; poison messages are quarantined and re-processable; identical across providers | vendor-native DLQ **not used** (behavior diverges per provider) |
| Compute | **Azure Container Apps** (Consumption) - five independently packaged runtime services plus bounded Jobs, rendered from **OCI images + a Knative-compatible manifest subset** (see [csp-neutrality.md](csp-neutrality.md#2-runtime-contract---oci-image--knative-compatible-manifest)) | independent service scaling and bounded jobs without changing the headless core contract; manifests also render to Cloud Run / App Runner / Knative on K8s | Cloud Run (native Knative), App Runner, Knative on AKS/EKS/GKE; AKS when custom networking/DaemonSets/GPU are needed |
| Light triggers | **Container Apps Jobs** (same environment as Compute); renders to K8s `CronJob` / Cloud Run Job / EventBridge on other targets | out-of-band change detection, cost-anomaly hooks, scheduled probes - avoids provisioning a separate Functions plan | Azure Functions if a native binding is required; Knative eventing |
| State / audit / KPI | **PostgreSQL** (default) or **Cosmos DB** | append-only audit log, pattern library, KPI store; also hosts the runtime ontology instance state ([llm-strategy.md § Ontology Storage Layout](llm-strategy.md#ontology-storage-layout)) | see [Data Store Selection](#data-store-selection-criteria) |
| Vector search (T1) | pgvector (co-located with PostgreSQL) | keep embeddings next to audit/state; one datastore to operate | dedicated vector DB (Qdrant/Milvus) at higher scale - see [Vector Search Rationale](#vector-search-rationale) |
| Secret store | **Container Apps native secret + Key Vault reference** on Azure; app reads env vars only via the injected `SecretProvider` - see [csp-neutrality.md](csp-neutrality.md#3-secret-contract---environment--k8s-secret) | app never imports a secret SDK; on non-Azure targets **External Secrets Operator (ESO)** bridges AWS Secrets Manager / GCP Secret Manager / HashiCorp Vault to the same env contract | ESO + Secrets Manager / GCP Secret Manager / Vault; SOPS + age for dev/local only |
| Feature flags / shadow toggles | OSS flag service (OpenFeature + flagd) | gate shadow-vs-enforce promotion per action without redeploy | config-driven flags in the state store |
| DB migrations | ordered plain SQL files under `migrations/` tracked by `migrations/0000_execution_order.json` and verified by `fdai-xtask check-migrations` | schema changes are deterministic, reviewable, ordered, and free of interpreter runtime dependencies | Flyway / Prisma Migrate (if an external migration runner is preferred) |
| Operator Console | **Pure-Rust `console_rs/` (`fdai-console-v1`)** - Axum SSR + embedded templates + modular vanilla JS/CSS + Typst PDF | zero Node runtime required for local/deployed Console operation, live PostgreSQL read projections, SSE chat streaming, and deterministic PDF reports | Legacy Vite/React SPA under `console/` (optional UI editing surface) |
| CI/CD | GitHub Actions or Azure Pipelines | runs lint, tests, coverage gate, secret scan (gitleaks), dependency/SBOM audit | GitLab CI |
| PR gate | **GitHub App** (Checks API) or Azure DevOps service hooks | audit/rollback/approval already live in git | remediation delivered as PRs regardless of host |
| HIL channel | **Bot Framework / Teams** Adaptive Cards | reach operators where they are | Slack adapter; email/webhook fallback behind a notifier interface - see [channels-and-notifications.md](../interfaces/channels-and-notifications.md) |
| LLM access (T2) | provider-agnostic gateway/router over 2+ distinct models | mixed-model cross-check per [llm-strategy.md](llm-strategy.md); models resolve from a capability-preferences registry, and the weekly proposal-only reconciler opens reviewed draft replacements without activation authority. Expiry holds and governed-run evidence remain incomplete - [llm-strategy.md § Model Provisioning and Lifecycle](llm-strategy.md#model-provisioning-and-lifecycle) | LiteLLM/OpenRouter-style router |
| Observability | OpenTelemetry (traces/metrics/logs) → collector → backend (**Log Analytics** with App Insights bound to it - no separate APM resource) | measurement-first requires first-class telemetry; retention defaults to 30 days and is UI-configurable ([deploy-and-onboard.md](../deployment/deploy-and-onboard.md#azure-resource-inventory-minimum-set)) | Prometheus + Grafana + Tempo/Loki (OSS); vendor APM |
| LLM trace viewer (development only) | Arize Phoenix, fed by an OTLP export of metered LLM calls; off by default behind `FDAI_PHOENIX_TRACING_ENABLED` (legacy `tools/phoenix`, removed after the Pure-Rust cutover) | inspect measured token usage, latency, and per-conversation grouping without a collector deployment; exports bounded metadata by default and redacted conversation text only with `FDAI_PHOENIX_CAPTURE_CONTENT` on a loopback endpoint, and the metering store stays the system of record | Langfuse; any OTLP-compatible trace backend |

## Data Store Selection Criteria

The default is **PostgreSQL**; choose per these criteria rather than by preference:

- **Relational + audit integrity**: append-only audit log, foreign keys, and transactional
  writes favor PostgreSQL.
- **Co-located vectors**: pgvector keeps T1 embeddings in the same store - simpler ops, one
  backup/restore path.
- **Global distribution / multi-region write / elastic partitioned scale**: favor Cosmos DB
  when write volume or geo-distribution outgrows a single primary.
- **Portability**: PostgreSQL runs identically across clouds and locally; Cosmos DB is
  Azure-specific and therefore must sit behind the state-store adapter.
- **Cost model**: PostgreSQL is provisioned/predictable; Cosmos DB is RU-metered - validate
  against expected audit-write throughput before committing.

## Vector Search Rationale

- **Start with pgvector**: one datastore, transactional consistency with audit/state, adequate
  for T1 similarity reuse at low-to-moderate corpus sizes.
- **Graduate to a dedicated vector DB** when any hold: corpus exceeds roughly 10^6-10^7 vectors,
  p95 recall/latency targets fail with HNSW/IVFFlat tuning, or embedding refresh contends with
  transactional load.
- **Embedding model** is a separate decision (local/self-hosted vs hosted API) driven by cost
  and privacy; keep it behind the same LLM-gateway interface and versioned as config.
- Index type, dimension count, and distance metric are configuration, not hard-coded.

## OSS License Posture

- Prefer permissive/weak-copyleft licenses (Apache-2.0, MIT, MPL-2.0) for anything compiled or
  linked into the core; document each new dependency's license in the PR per
  [coding-conventions.instructions.md](../../../.github/instructions/coding-conventions.instructions.md).
- **Terraform note**: Terraform moved to the BUSL-1.1 license; use **OpenTofu** (MPL-2.0) if a
  strictly OSS IaC toolchain is required. The `.tf` module ecosystem remains compatible.
- Avoid AGPL for redistributed components unless the compliance impact is reviewed and accepted.

## IaC Scanners and Rule Sources (OSS)

- **Checkov, tfsec, KICS, Trivy** - IaC/misconfig scanning.
- **kube-bench** - CIS Kubernetes benchmark checks.
- **OPA/Gatekeeper** libraries - reusable policy bundles.
- **OpenCost** - cost/unit-economics signals for FinOps.
- **Chaos Mesh** (or Azure Chaos Studio) - DR/Chaos experiments.

These feed the rule catalog ([phase-1-rule-catalog-t0.md](../phases/phase-1-rule-catalog-t0.md)).

## Supply-Chain and Quality Tooling

- **Lockfiles** (`Cargo.lock`) pin every workspace dependency; CI and local builds default to `--locked` (`--offline` when air-gapped), and [`deny.toml`](../../../deny.toml) blocks forbidden crates (`pyo3`, `rustpython`, `inline-python`).
- **Secret scanning** (gitleaks) and **dependency/vulnerability audit** run in CI and block on
  high-severity findings.
- **Linters/formatters** (`cargo fmt`, `cargo check --workspace`, strict workspace Clippy rules forbidding `unsafe_code` and denying `unwrap_used`, `expect_used`, `panic`, and `todo`) and **architectural gates** (`cargo run -p fdai-xtask -- verify|check-migrations|check-hygiene`) plus `cargo test --workspace` are part of the required verification gate, matching [coding-conventions.instructions.md](../../../.github/instructions/coding-conventions.instructions.md).
- Generate an **SBOM** for released artifacts to support downstream fork audits.

## Local Development

- Docker Compose brings up **PostgreSQL with pgvector** so local schema and vector behavior
  match production (SQLite is avoided for integration paths because it lacks pgvector).
- **Event-bus fidelity**: local runs use a **Kafka-compatible broker in Docker** (`redpanda`
  single-node or `apache/kafka` container) so ordering, consumer groups, and DLQ semantics
  match production behind the same event interface. Cloud-integration tests re-verify
  against the Event Hubs Kafka endpoint before promotion.
- Deterministic engine and risk gate run fully offline (no cloud calls) for fast unit tests.
- **LLM mode is independent from environment**: `llm.mode` defaults to `local-fake` and
  binds deterministic in-memory fakes without Azure credentials or token cost. Local or deployed
  runtimes may explicitly select `llm.mode == "azure"`; `runtime.env` never chooses the
  evidence/model profile. Azure adapters live under `crates/adapters/fdai-adapter-cloud/` and
  `services_rs/core-control-plane/` and are wired only by service composition roots. Full parity
  contract + work plan: [dev-and-deploy-parity.md](../deployment/dev-and-deploy-parity.md).
- Fixtures for rule-catalog entries and event payloads are English and secret-free.

## Open Decisions

Tracked as lightweight decision records; each stays open until Status is Decided. Full ADRs
land under the project structure defined in
[project-structure.md](project-structure.md).

### OD-1: Core runtime language

- **Context**: compile-time safety, hexagonal core isolation, distroless single-binary packaging,
  and unified governance across services, console, lifecycle hubs, extensions, and CLI tooling.
- **Options**: Rust (Pure-Rust Cargo workspace) · Python 3.12+ (legacy prototype) · Go · TypeScript (Node).
- **Criteria**: memory and type safety, hexagonal boundary enforcement, distroless CVE footprint,
  runtime latency, and operational simplicity.
- **Status**: **Decided - Pure-Rust (stable Cargo workspace) per [ADR-0005](decisions/0005-pure-rust-runtime-cutover.md), superseding the initial Python 3.12+ prototype.**
  Rationale: (i) compile-time hexagonal isolation ensures `crates/core/fdai-domain-core` never
  imports network, database, or process I/O crates; (ii) workspace lints enforce
  `unsafe_code = "forbid"` and deny `unwrap_used`, `expect_used`, `panic`, and `todo`; (iii) all
  six backend services, four lifecycle hubs/agents, four extensions, the operator console
  (`console_rs/`), and `fdai-deployment-cli` ship from one locked workspace into distroless OCI
  images (`deploy_rs/Dockerfile.distroless`) with zero Python runtime dependency. Legacy Python
  code is retained read-only under `_archive/python/` for historical audit traceability only.
- **Crate layout**: Hexagonal shared libraries live under `crates/{core,ports,contracts,adapters,domain}/`;
  deployable binaries live under `services_rs/*`, `console_rs/`, `lifecycle_rs/*`, `extensions_rs/*`,
  `tools_rs/*`, and `benchmarks_rs/*`. Rust crate and directory names follow ASCII kebab-case or
  snake_case per [language.instructions.md](../../../.github/instructions/language.instructions.md).
- **Workspace resolution**: one root [`Cargo.toml`](../../../Cargo.toml) and `Cargo.lock` coordinate
  all 28 workspace crates, while [`deny.toml`](../../../deny.toml) and `tools_rs/fdai-xtask`
  enforce Zero-Python active paths, hexagonal core isolation, and SQL migration parity.

### OD-2: Primary state store

- **Context**: audit log, pattern library, and T1 embeddings.
- **Options**: PostgreSQL + pgvector · Cosmos DB.
- **Criteria**: see [Data Store Selection](#data-store-selection-criteria) (portability, scale,
  cost model).
- **Status**: **Decided - PostgreSQL Flexible Server + pgvector.** It is implemented in
  `infra/modules/state-store/postgres-flex/` and selected by the root Terraform module. Cosmos
  DB remains a measured-scale alternative behind the `StateStore` provider; it is not part of
  the day-zero inventory.

### OD-3: Multi-cloud event bus (Phase 4 - TBD)

- **Context**: portability beyond Azure's event services. Non-Azure targets are TBD (see
  [FDAI Core Principles](../../../.github/copilot-instructions.md#fdai-core-principles-must));
  revisit only when a non-Azure adapter is scoped.
- **Options**: extend the current Kafka wire contract to another managed Kafka target · NATS
  JetStream · another log implementation that preserves ordering, replay, and DLQ semantics.
- **Criteria**: ordering + DLQ guarantees, replay needs, operational cost, CSP neutrality.
- **Status**: Deferred (TBD) - Azure remains the only implemented target, using Event Hubs
  through its Kafka endpoint. The Azure bus decision is complete; this item covers only a
  future non-Azure implementation.

## Related docs

| To learn about | Read |
|----------------|------|
| Delivery status and remaining work | [Implementation ledger](../../roadmap-implementation/architecture/tech-stack.md) |
