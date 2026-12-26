---
title: Multi-Service Repository Layout
---
# Multi-Service Repository Layout

FDAI uses one Pure-Rust Cargo workspace ([`Cargo.toml`](../../../Cargo.toml) + `Cargo.lock`)
containing 28 crates across six independently deployable backend services (`services_rs/`), the
standalone Operator Console (`console_rs/`), four lifecycle components (`lifecycle_rs/`), four
optional extensions (`extensions_rs/`), shared hexagonal core/port/contract/adapter libraries
(`crates/`), CLI and verification tooling (`tools_rs/`), and benchmark harnesses (`benchmarks_rs/`).
See [ADR-0005](decisions/0005-pure-rust-runtime-cutover.md) for the Pure-Rust cutover decision;
legacy Python packages are retained read-only under `_archive/python/`.

Shared dependency constraints and security floors are pinned once in `[workspace.dependencies]` in
[`Cargo.toml`](../../../Cargo.toml), locked in `Cargo.lock`, and audited with
[`deny.toml`](../../../deny.toml) (which bans embedded Python runtimes such as `pyo3`,
`rustpython`, and `inline-python`).

## Packaging contract

| Surface | Ownership contract |
|---------|--------------------|
| Backend services (`services_rs/*`) | Each `services_rs/*` crate owns its `Cargo.toml`, Axum binary entrypoint (`src/main.rs`), route/handler library (`src/lib.rs`, plus `src/migrated/` where the service still serves ported route tables), and unit/integration tests. Six services cover `core-control-plane`, `operator-service`, `document-ingestion-api`, `document-processing-worker`, `isolated-executor`, and `system-knowledge-service`. |
| Hexagonal shared crates (`crates/*`) | `crates/core/fdai-domain-core` owns pure domain logic and is enforced free of network, DB, and process I/O (`axum`, `reqwest`, `sqlx`, `rdkafka`, `azure_`, `tokio`, `std::net`, `std::process::Command`). `crates/ports/fdai-ports` owns provider-neutral traits. `crates/contracts/{fdai-contracts,fdai-diagnostics}` own versioned cross-service wire types and local diagnostic contracts. `crates/adapters/{fdai-adapter-postgres,fdai-adapter-kafka,fdai-adapter-cloud,fdai-http-runtime}` own real async Tokio/Axum/rustls drivers. |
| Operator Console (`console_rs/`) | `fdai-console-v1` is a standalone Pure-Rust Axum SSR console serving 8 domain hubs, embedded templates, modular vanilla JS/CSS assets, live PostgreSQL read projections, SSE chat streaming, and Typst PDF report generation without a Node.js runtime. |
| Lifecycle & Release Hub (`lifecycle_rs/*`) | `lifecycle_rs/{agent,hub,manager,release-hub}` own fleet release governance, signed bundle metadata, and managed lifecycle operations with prebuilt UI bundles under `lifecycle_rs/{hub,release-hub}/ui/dist`. |
| Optional extensions (`extensions_rs/*`) | `extensions_rs/{aks-commerce,code-assurance,cost-governance,governed-chaos-provider}` package optional capabilities cleanly without polluting core crates. |
| CLI & workspace gates (`tools_rs/*`) | `tools_rs/fdai-deployment-cli` owns Azure/offline deployment CLI workflows (`fdaictl`). `tools_rs/fdai-xtask` enforces Zero-Python active paths, hexagonal core isolation, SQL migration integrity, framework-surface manifests, and repository hygiene (`make gates`). |
| Ordered SQL migrations (`migrations/`) | All database schema migrations are plain SQL files ordered by `migrations/0000_execution_order.json` and verified symmetrically by `cargo run -p fdai-xtask -- check-migrations`. |
| Distroless container images (`deploy_rs/`) | `deploy_rs/Dockerfile.distroless`, `deploy_rs/Dockerfile.hubs.rust`, and `deploy_rs/Dockerfile.aks-observer` build minimal Rust runtime images; `deploy_rs/start-fullstack-rust.sh` launches all 9 local Pure-Rust Axum services (`make rust-fullstack-up`). |
| Service communication | Services exchange versioned contracts (`crates/contracts/fdai-contracts`) over PostgreSQL-owned projections and the Kafka wire-protocol event bus. One service binary never imports another service binary; only `isolated-executor` may hold cloud mutation authority. |

## Multi-Service Repository Layout

```text
fdai/
├── Cargo.toml                         # Pure-Rust workspace manifest (28 crates) + strict Clippy/forbid(unsafe_code) lints
├── Cargo.lock                         # Single locked workspace dependency graph
├── deny.toml                          # License/advisory policy + ban on pyo3 / rustpython / inline-python
├── rust_cutover_manifest.json         # Cutover state (`cutover_complete: true`) and managed crate hash inventory
├── crates/                            # Hexagonal shared libraries
│   ├── core/fdai-domain-core/         # I/O-free domain core: causal ontology (Pearl Rung 2/3), anti-hallucination, assurance twin, change verification, conversation grounding, command deck, IAM catalog, code security, k8s/network analyzers
│   ├── ports/fdai-ports/              # CSP-neutral traits & ports (state store, event bus, cloud, secrets, change bridges)
│   ├── contracts/
│   │   ├── fdai-contracts/            # Versioned wire contracts, IAM groups, change management, AKS connector, higher-order monitor
│   │   └── fdai-diagnostics/          # Local-only runtime diagnostics contracts
│   ├── adapters/
│   │   ├── fdai-adapter-postgres/     # Async PostgreSQL + pgvector + temporal/causal ontology driver (tokio-rustls)
│   │   ├── fdai-adapter-kafka/        # Async Kafka wire-protocol event bus driver (tokio-rustls)
│   │   ├── fdai-adapter-cloud/        # Async Azure REST/OpenAI/model-provisioning adapter (hyper-rustls)
│   │   └── fdai-http-runtime/         # Shared Axum 0.8 runtime, Entra auth, CORS, SSE, local Rust OCR, live infra wiring
│   └── domain/evaluation-sdk/         # Evaluation and benchmark SDK contracts
├── services_rs/                       # 6 independently deployable Pure-Rust Axum services
│   ├── core-control-plane/            # Pantheon control loop, deliberations, Azure observers, AKS outbound connector, ontology sync, AI MCP & rule evolution
│   ├── operator-service/              # Authenticated operator APIs, read models, SSE relays, subscription shield projection
│   ├── document-ingestion-api/        # Document upload intake, connector state, ingestion policy
│   ├── document-processing-worker/    # Durable extraction, Rust OCR, indexing, publication
│   ├── isolated-executor/             # Thor-owned command execution, safeguards, execution receipts
│   └── system-knowledge-service/      # Release-bound repository knowledge retrieval (read-only)
├── console_rs/                        # Pure-Rust Axum SSR Operator Console v1 (`fdai-console-v1`, :5290) + Typst PDF engine
├── lifecycle_rs/                      # Managed fleet lifecycle: `agent/`, `hub/` (:8021), `manager/`, `release-hub/` (:8022)
├── extensions_rs/                     # Optional capabilities: `aks-commerce/`, `code-assurance/`, `cost-governance/`, `governed-chaos-provider/`
├── tools_rs/                          # `fdai-deployment-cli/` (`fdaictl`) and `fdai-xtask/` (workspace quality/architecture gates)
├── benchmarks_rs/                     # `cybergym/` and `sregym/` Rust benchmark harnesses
├── migrations/                        # Ordered plain SQL migrations (`0000_execution_order.json`, `0000_migration_manifest.json`)
├── deploy_rs/                         # Distroless Dockerfiles, K8s manifests, `start-fullstack-rust.sh` / `stop-fullstack-rust.sh`
├── rule-catalog/                      # Catalog-as-code schemas, vocabulary, rules, prompts, collected sources
├── policies/                          # OPA/Rego policy-as-code consumed by T0 and T2 verifier
├── infra/                             # Terraform (HCL) modules + local docker-compose (`infra/local/`)
├── console/ & cli/                    # Legacy Vite/Preact SPA source & Ink operator CLI
├── site/                              # Astro / Starlight bilingual documentation site
├── docs/roadmap/ & docs/roadmap-implementation/  # Design docs (EN+KO) and append-only implementation ledgers
├── scripts/ & .githooks/              # Integrity, deployment, doc-link checks, and Pure-Rust pre-commit/pre-push hooks
├── _archive/python/                   # Read-only historical archive of pre-cutover Python implementation
└── .github/                           # Instructions, skills, and CI/CD workflows
```

> Directory and crate names follow the canonical vocabulary in [language.instructions.md](../../../.github/instructions/language.instructions.md):
> `trust-router`, `deterministic-engine`, `rule-catalog`, `risk-gate`, `remediation-pr`, `shadow-mode`, and `HIL`.
> Each crate owns its unit and integration tests (`cargo test -p <crate>`), and `make check` validates the full workspace.

## Related docs

| To learn about | Read |
|----------------|------|
| Pure-Rust cutover decision | [ADR-0005](decisions/0005-pure-rust-runtime-cutover.md) |
| Module boundaries, extension seams, and composition | [Project Structure](project-structure.md) |
| Service extraction evidence and retired compatibility paths | [Service Decomposition Execution Plan](service-decomposition-execution-plan.md) |
| Service promotion and data ownership | [Service Graduation and Data Ownership](service-graduation-and-ownership.md) |
| Delivery status and remaining work | [Implementation ledger](../../roadmap-implementation/architecture/multi-service-repository-layout.md) |
