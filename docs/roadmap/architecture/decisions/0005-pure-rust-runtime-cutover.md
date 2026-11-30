---
title: ADR-0005 Pure-Rust Runtime Cutover and Hexagonal Workspace
---
# ADR-0005: Pure-Rust Runtime Cutover and Hexagonal Workspace

This record captures the completed architectural cutover of FDAI's runtime services, shared
contracts, domain core, operator console, lifecycle hubs, extensions, deployment CLI, and
verification tooling from Python to a single Pure-Rust Cargo workspace.

## Status

**Accepted:** 2026-11-30. Implemented and cut over across the workspace
([`rust_cutover_manifest.json`](../../../../rust_cutover_manifest.json),
[`Cargo.toml`](../../../../Cargo.toml)).

Supersedes the Python 3.12 runtime language decision in
[Technology Stack (`OD-1`)](../tech-stack.md#od-1-core-runtime-language) and the legacy Python
packaging layout in
[Multi-Service Repository Layout](../multi-service-repository-layout.md).

## Context

The initial FDAI prototype validated the 3-tier trust router, 15-agent Pantheon, operating
ontology, and multi-service control plane in Python 3.12+ with FastAPI, Uvicorn, Pydantic,
Alembic, uv, pytest, Ruff, and mypy. As the platform moved toward production hardening and
distroless deployment, three structural pressures emerged:

- **Compile-time safety and strict boundaries:** The safety-critical control plane benefits from
  enforcing hexagonal isolation (`crates/core/fdai-domain-core` free of network, database, and
  process I/O), forbidding `unsafe` code, and denying `unwrap`, `expect`, `panic`, and `todo` at
  compile time across workspace crates.
- **Single-binary operational footprint:** Distroless containers with statically linked Rust
  binaries reduce runtime attack surface, eliminate interpreter/wheel drift, and remove Python
  runtime dependencies from production images.
- **Unified workspace governance:** Maintaining separate Python, Node, and shell orchestration
  created duplicate manifests, slow test cold starts, and packaging overhead across six backend
  services, four lifecycle components, four extensions, and the operator console.

## Decision

FDAI operates as a **100% Pure-Rust Cargo workspace** (`Cargo.toml` + `Cargo.lock`) with 28
workspace crates organized along hexagonal boundaries:

1. **Hexagonal shared crates (`crates/`):**
   - `crates/core/fdai-domain-core`: pure domain logic, operating ontology, causal kernel (Pearl
     Rung 2/3), anti-hallucination guards, assurance twin, change verification, and conversation
     grounding. Enforced free of `axum`, `reqwest`, `sqlx`, `rdkafka`, `azure_`, `tokio`,
     `std::net`, and `std::process::Command`.
   - `crates/ports/fdai-ports`: provider-neutral traits and ports.
   - `crates/contracts/fdai-contracts` and `crates/contracts/fdai-diagnostics`: versioned
     cross-service wire types and local runtime diagnostics contracts.
   - `crates/adapters/`: real async drivers (`fdai-adapter-postgres`, `fdai-adapter-kafka`,
     `fdai-adapter-cloud`, `fdai-http-runtime`) built on `tokio`, `axum 0.8`, `hyper-rustls`,
     `tokio-rustls`, `ring`, and `serde`.
   - `crates/domain/evaluation-sdk`: evaluation and benchmark SDK contracts.
2. **Independently deployable backend services (`services_rs/`):**
   - `services_rs/core-control-plane`, `services_rs/operator-service`,
     `services_rs/document-ingestion-api`, `services_rs/document-processing-worker`,
     `services_rs/isolated-executor`, and `services_rs/system-knowledge-service`.
3. **Standalone Pure-Rust Operator Console (`console_rs/`):**
   - `fdai-console-v4` serves the operator UI directly over Axum (`http://127.0.0.1:5290`) with
     embedded templates, modular vanilla JS/CSS assets, live PostgreSQL read projections,
     streaming chat, and Typst-backed PDF report generation.
4. **Lifecycle, extensions, tools, and benchmarks:**
   - `lifecycle_rs/{agent,hub,manager,release-hub}`
   - `extensions_rs/{aks-commerce,code-assurance,cost-governance,governed-chaos-provider}`
   - `tools_rs/fdai-deployment-cli` and `tools_rs/fdai-xtask`
   - `benchmarks_rs/{cybergym,sregym}`
5. **Ordered SQL migrations and Distroless packaging:**
   - All schema migrations are versioned plain SQL files under `migrations/` ordered by
     `migrations/0000_execution_order.json` and checked by `fdai-xtask check-migrations`.
   - Container images build from `deploy_rs/Dockerfile.distroless`, `deploy_rs/Dockerfile.hubs.rust`,
     and `deploy_rs/Dockerfile.aks-observer`.
6. **Zero-Python enforcement and historical archive:**
   - `deny.toml` bans embedded Python runtimes (`pyo3`, `rustpython`, `inline-python`).
   - `tools_rs/fdai-xtask` and `.githooks/pre-commit` / `.githooks/pre-push` enforce Zero-Python
     active paths, hexagonal core isolation, SQL migration parity, and workspace hygiene.
   - Legacy Python implementations are preserved read-only under `_archive/python/` for audit
     traceability only and are not part of active builds or deployments.

### Boundaries that do not change

- All nine [FDAI Constitution](../fdai-constitution.md) principles, the fixed 15-agent Pantheon,
  the 3-tier trust router (`T0` / `T1` / `T2`), the seven execution safeguards, shadow-first
  promotion, and the independent runtime axes from
  [ADR-0002](0002-independent-runtime-axes.md) remain unchanged.
- Single-writer service ownership, CSP-neutral adapters (Azure implemented target, OPA/Rego
  policy-as-code, Terraform IaC, Kafka wire protocol on Event Hubs, PostgreSQL + pgvector), and
  the protected framework surface (`scripts/lib/framework-surface.txt`) remain enforced.

## Alternatives

| Option | Outcome |
|--------|---------|
| Keep Python 3.12+ for all backend services | Superseded. Higher container footprint, runtime type drift, and duplicate packaging overhead across 15+ distributions. |
| Hybrid Rust core with PyO3 bindings into Python services | Rejected. Introduces FFI boundary complexity, interpreter lifecycle hazards, and dual toolchains (`pyo3` is explicitly banned in `deny.toml`). |
| Incremental Go rewrite of `event-ingest` only | Not selected. Splitting languages across services fragments shared domain contracts and ontology types. |

## Consequences

- **Positive:** Compile-time enforcement of hexagonal core isolation, `unsafe_code = "forbid"`,
  and strict Clippy lints; single lockfile (`Cargo.lock`); fast local launch (`make console-v4-up`,
  `make rust-fullstack-up`); distroless runtime images with minimal CVE surface.
- **Negative:** Contributors require a Rust stable toolchain (`rustup` / `cargo`); initial cold
  workspace compilation takes longer than interpreted startup without warm build caches.
- **Operational:** Local and CI verification centers on `cargo check --workspace`,
  `cargo test --workspace`, and `cargo run -p fdai-xtask -- verify|check-migrations|check-hygiene`
  (`make check`).
- **Documentation:** Historical evidence records in `docs/roadmap-implementation/` preserve
  append-only provenance while referencing active Rust crates and archived Python artifacts
  explicitly.

## Evidence

- Workspace manifest and lint policy: [`Cargo.toml`](../../../../Cargo.toml),
  [`deny.toml`](../../../../deny.toml)
- Cutover manifest: [`rust_cutover_manifest.json`](../../../../rust_cutover_manifest.json)
- Architectural and Zero-Python gate runner: [`tools_rs/fdai-xtask/`](../../../../tools_rs/fdai-xtask/)
- Local and container launch artifacts: [`Makefile`](../../../../Makefile),
  [`deploy_rs/`](../../../../deploy_rs/), [`migrations/`](../../../../migrations/)
- Protected framework surface: [`scripts/lib/framework-surface.txt`](../../../../scripts/lib/framework-surface.txt)

## Next steps

| To learn about | Read |
|----------------|------|
| Updated technology stack | [Technology Stack](../tech-stack.md) |
| Physical Rust workspace layout | [Multi-Service Repository Layout](../multi-service-repository-layout.md) |
| Subsystem to crate mapping | [Code Map](../code-map.md) |
| Local development commands | [Local development setup](../../../../DEVELOPING.md) |
