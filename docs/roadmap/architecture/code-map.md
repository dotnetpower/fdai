---
title: Code Map
---
# Code Map

This page maps FDAI runtime distributions and repository areas to their source, tests, and owning designs. Use it to find an implementation boundary, not to track feature status or implementation history.

> **Scope:** This index records stable repository ownership. Each linked design owns its behavior and current implementation ledger.
>
> **Historical record:** The retired mixed-purpose status ledger remains in the [archived Code Map implementation ledger](../../roadmap-implementation/architecture/code-map.md).

## Design at a glance

- **Hexagonal crate ownership:** Pure domain logic lives in `crates/core/fdai-domain-core` (enforced I/O-free), provider traits live in `crates/ports/fdai-ports`, wire contracts live in `crates/contracts/`, and async runtime/infrastructure drivers live in `crates/adapters/`.
- **Service ownership:** Each deployable Rust service under `services_rs/` and `lifecycle_rs/` owns its `Cargo.toml`, Axum entrypoint, handlers, and tests.
- **Standalone Console:** `console_rs/` (`fdai-console-v1`) serves the Pure-Rust operator web console over Axum without requiring a Node.js runtime.
- **Workspace gates:** `tools_rs/fdai-xtask/` enforces Zero-Python active boundaries, hexagonal core isolation, SQL migration ordering (`migrations/`), and repository hygiene. Legacy Python code is archived read-only under `_archive/python/`.

## Physical crate and service ownership

| Owner | Crate / Source | Tests | Binary / Library |
|-------|----------------|-------|------------------|
| Core Control Plane | [services_rs/core-control-plane](../../../services_rs/core-control-plane/src/) | `cargo test -p fdai-core-control-plane` | `fdai-core-control-plane` |
| Operator Service | [services_rs/operator-service](../../../services_rs/operator-service/src/) | `cargo test -p fdai-operator-service` | `fdai-operator-service` |
| Document Ingestion API | [services_rs/document-ingestion-api](../../../services_rs/document-ingestion-api/src/) | `cargo test -p fdai-document-ingestion-api` | `fdai-document-ingestion-api` |
| Document Processing Worker | [services_rs/document-processing-worker](../../../services_rs/document-processing-worker/src/) | `cargo test -p fdai-document-processing-worker` | `fdai-document-processing-worker` |
| Isolated Executor | [services_rs/isolated-executor](../../../services_rs/isolated-executor/src/) | `cargo test -p fdai-isolated-executor` | `fdai-isolated-executor` |
| System Knowledge Service | [services_rs/system-knowledge-service](../../../services_rs/system-knowledge-service/src/) | `cargo test -p fdai-system-knowledge-service` | `fdai-system-knowledge-service` |
| Operator Console v1 | [console_rs](../../../console_rs/src/) | `cargo test -p fdai-console-v1` | `fdai-console-v1` |
| Domain Core (I/O-free) | [crates/core/fdai-domain-core](../../../crates/core/fdai-domain-core/src/) | `cargo test -p fdai-domain-core` | `fdai-domain-core` |
| Provider Ports | [crates/ports/fdai-ports](../../../crates/ports/fdai-ports/src/) | `cargo test -p fdai-ports` | `fdai-ports` |
| Service Contracts | [crates/contracts/fdai-contracts](../../../crates/contracts/fdai-contracts/src/) | `cargo test -p fdai-contracts` | `fdai-contracts` |
| Runtime Diagnostics | [crates/contracts/fdai-diagnostics](../../../crates/contracts/fdai-diagnostics/src/) | `cargo test -p fdai-diagnostics` | `fdai-diagnostics` |
| Infrastructure Adapters | [crates/adapters](../../../crates/adapters/) (`postgres`, `kafka`, `cloud`, `http-runtime`) | `cargo test -p fdai-adapter-postgres -p fdai-adapter-kafka -p fdai-adapter-cloud -p fdai-http-runtime` | Workspace adapter crates |
| Lifecycle Hub / Agent / Manager / Release Hub | [lifecycle_rs](../../../lifecycle_rs/) (`hub`, `agent`, `manager`, `release-hub`) | `cargo test -p fdai-hub -p fdai-agent -p fdai-manager -p fdai-release-hub` | Lifecycle binaries |
| Optional Extensions | [extensions_rs](../../../extensions_rs/) (`aks-commerce`, `code-assurance`, `cost-governance`, `governed-chaos-provider`) | `cargo test -p fdai-aks-commerce -p fdai-code-assurance -p fdai-cost-governance -p fdai-governed-chaos-provider` | Extension crates |
| Deployment CLI & Workspace Gates | [tools_rs/fdai-deployment-cli](../../../tools_rs/fdai-deployment-cli/src/) and [tools_rs/fdai-xtask](../../../tools_rs/fdai-xtask/src/) | `cargo test -p fdai-deployment-cli -p fdai-xtask` | `fdai-deployment-cli`, `fdai-xtask` |
| Evaluation SDK & Benchmarks | [crates/domain/evaluation-sdk](../../../crates/domain/evaluation-sdk/src/) and [benchmarks_rs](../../../benchmarks_rs/) (`cybergym`, `sregym`) | `cargo test -p fdai-evaluation-sdk -p fdai-bench-cybergym -p fdai-bench-sregym` | Evaluation & benchmark crates |

## Core Control Plane and domain map

Domain logic is split cleanly between the I/O-free [`fdai-domain-core`](../../../crates/core/fdai-domain-core/src/) crate and the wired runtime binary [`services_rs/core-control-plane`](../../../services_rs/core-control-plane/src/).

| Area | Source | Owning design |
|------|--------|---------------|
| Control loop, Pantheon runtime, and deliberations | [pantheon_control_loop/](../../../services_rs/core-control-plane/src/pantheon_control_loop/), [pantheon_deliberation/](../../../services_rs/core-control-plane/src/pantheon_deliberation/), and [fdai-domain-core](../../../crates/core/fdai-domain-core/src/) | [Execution Model](../decisioning/execution-model.md) and [Agent Pantheon](../agents/agent-pantheon.md) |
| Conversation grounding, anti-hallucination, and command deck | [conversation_grounding/](../../../crates/core/fdai-domain-core/src/conversation_grounding/), [anti_hallucination.rs](../../../crates/core/fdai-domain-core/src/anti_hallucination.rs), and [constitutional_command_deck.rs](../../../crates/core/fdai-domain-core/src/constitutional_command_deck.rs) | [Hierarchical Conversation Planning](../interfaces/hierarchical-conversation-planning.md) |
| Causal ontology, Assurance Twin, and catalog sync | [causal_ontology.rs](../../../crates/core/fdai-domain-core/src/causal_ontology.rs), [assurance_twin_core.rs](../../../crates/core/fdai-domain-core/src/assurance_twin_core.rs), [ontology_catalog_sync.rs](../../../services_rs/core-control-plane/src/ontology_catalog_sync.rs), and [catalog_sync.rs](../../../services_rs/core-control-plane/src/catalog_sync.rs) | [Operating Ontology Platform](operating-ontology-platform.md) |
| Change management and verification | [change_management.rs](../../../crates/core/fdai-domain-core/src/change_management.rs) and [change_verification.rs](../../../crates/core/fdai-domain-core/src/change_verification.rs) | [Commercial Change Management Integration](../change-management/commercial-change-management-integration.md) |
| Observers, AKS outbound connector, and workload/network analyzers | [azure_inventory_observer/](../../../services_rs/core-control-plane/src/azure_inventory_observer/), [azure_log_observer.rs](../../../services_rs/core-control-plane/src/azure_log_observer.rs), [aks_outbound_connector.rs](../../../services_rs/core-control-plane/src/aks_outbound_connector.rs), [k8s_workload_analyzer.rs](../../../crates/core/fdai-domain-core/src/k8s_workload_analyzer.rs), and [network_posture_analyzer.rs](../../../crates/core/fdai-domain-core/src/network_posture_analyzer.rs) | [Observability and Detection](../rules-and-detection/observability-and-detection.md) and [AKS Outbound Connector](aks-outbound-connector.md) |
| Enterprise code security and supply-chain guard | [code_security_enterprise.rs](../../../crates/core/fdai-domain-core/src/code_security_enterprise.rs), [extensions_rs/code-assurance](../../../extensions_rs/code-assurance/src/), and [rule-catalog/code-security](../../../rule-catalog/code-security/) | [Code Security Findings](../operations/code-security-findings.md) and [Code Security Scanning](../operations/code-security-scanning.md) |
| Azure IAM permission groups | [azure_iam_catalog.rs](../../../crates/core/fdai-domain-core/src/azure_iam_catalog.rs) and [azure_iam_groups.rs](../../../crates/contracts/fdai-contracts/src/azure_iam_groups.rs) | [Azure IAM Permission Groups](azure-iam-permission-groups.md) |
| AI MCP and rule evolution | [ai_mcp_and_rule_evolution.rs](../../../services_rs/core-control-plane/src/ai_mcp_and_rule_evolution.rs) | [Rule Governance](../rules-and-detection/rule-governance.md) |
| Higher-order monitoring and migrated core modules | [higher_order_monitor.rs](../../../crates/core/fdai-domain-core/src/higher_order_monitor.rs) and [services_rs/core-control-plane/src/migrated](../../../services_rs/core-control-plane/src/migrated/) | [Project Structure](project-structure.md) |

## Independent service map

| Service | Responsibility | Crate map |
|---------|----------------|-----------|
| Operator Service | Authenticated operator APIs, read models, approval channels, subscription shield projection, and durable conversation projection | [services_rs/operator-service](../../../services_rs/operator-service/src/) and [design](../interfaces/operator-console.md) |
| Document Ingestion API | Upload intake, connector state, document policy, and ingestion publication | [services_rs/document-ingestion-api](../../../services_rs/document-ingestion-api/src/) and [design](../interfaces/document-ingestion.md) |
| Document Processing Worker | Durable extraction, local Rust OCR, indexing, and publication | [services_rs/document-processing-worker](../../../services_rs/document-processing-worker/src/) and [design](../interfaces/document-lifecycle-governance.md) |
| Isolated Executor | Thor-owned command handling, provider effects, and execution receipts | [services_rs/isolated-executor](../../../services_rs/isolated-executor/src/) and [design](../decisioning/execution-model.md) |
| System Knowledge Service | Release-bound repository knowledge retrieval through mutually exclusive Bot Framework or HMAC-authenticated Outgoing Webhook mention ingress, with no operational authority | [services_rs/system-knowledge-service](../../../services_rs/system-knowledge-service/src/) and [design](../interfaces/system-knowledge-service.md) |
| Operator Console v1 | Pure-Rust Axum SSR operator console with 8 domain hubs, live PostgreSQL read projections, streaming chat, and Typst PDF reports | [console_rs](../../../console_rs/) and [design](../interfaces/operator-console.md) |
| Lifecycle Hub & Release Hub | Fleet release cataloging, signed bundle governance, and managed upgrade control plane | [lifecycle_rs/hub](../../../lifecycle_rs/hub/) and [lifecycle_rs/release-hub](../../../lifecycle_rs/release-hub/) |

Services depend on [`fdai-contracts`](../../../crates/contracts/fdai-contracts/) and [`fdai-ports`](../../../crates/ports/fdai-ports/), never on another service's implementation crate. Local and deployed composition preserve the same logical topics, idempotency, readiness, and receipt boundaries.

## Shared crates

| Crate | Responsibility | Source |
|-------|----------------|--------|
| `fdai-contracts` | Versioned cross-process wire descriptors, codecs, readiness records, and compatibility checks without service composition or provider I/O | [crates/contracts/fdai-contracts](../../../crates/contracts/fdai-contracts/src/) |
| `fdai-diagnostics` | Explicit local-only CPU, memory, process, and stage profiling contracts with no product or execution authority | [crates/contracts/fdai-diagnostics](../../../crates/contracts/fdai-diagnostics/src/) |
| `fdai-ports` | Provider-neutral traits for state stores, event buses, cloud providers, secrets, and change bridges | [crates/ports/fdai-ports](../../../crates/ports/fdai-ports/src/) |
| `fdai-adapter-postgres`, `fdai-adapter-kafka`, `fdai-adapter-cloud`, `fdai-http-runtime` | Real async Tokio/Axum/rustls drivers implementing provider ports, auth, SSE, local OCR, and live infra wiring | [crates/adapters](../../../crates/adapters/) |

The [shared contract runtime reference](../../reference/shared-contract-runtime.md) documents version negotiation, logical topics, execution venues, and compatibility rules.

## Other repository owners

| Path | Responsibility |
|------|----------------|
| [Cargo.toml](../../../Cargo.toml) and [deny.toml](../../../deny.toml) | Pure-Rust workspace manifest, strict lint policy, and forbidden crate enforcement |
| [migrations](../../../migrations/) | Ordered plain SQL schema migrations (`0000_execution_order.json`) verified by `fdai-xtask check-migrations` |
| [deploy_rs](../../../deploy_rs/) | Distroless Dockerfiles, Kubernetes manifests, and local 9-service Rust fullstack launch scripts |
| [eval](../../../eval/) and [benchmarks_rs](../../../benchmarks_rs/) | Bilingual evaluation datasets and CyberGym / SREGym Rust benchmark harnesses |
| [rule-catalog](../../../rule-catalog/) | Catalog-as-code schemas, vocabulary, rules, and collected sources |
| [policies](../../../policies/) | OPA/Rego policy-as-code |
| [infra](../../../infra/) | Terraform modules and deployment roots |
| [console](../../../console/) and [cli](../../../cli/) | Legacy SPA UI source and operator CLI tooling |
| [scripts](../../../scripts/) | Repository integrity, deployment, and documentation link verification helpers |
| [_archive/python](https://github.com/dotnetpower/fdai/tree/68d2b06b9568f35a92428a00fd1daf81e3261053/_archive/python) | Read-only historical archive of pre-cutover Python implementations (excluded from builds and deployments) |

## Maintaining this map

- Update this page only when a stable owner, source root, test root, distribution, or owning design changes.
- Record behavior, implementation status, validation evidence, and delivery history in the owning design and its implementation ledger.
- Keep entries at subsystem or package granularity. Link to focused documents instead of appending feature narratives.
- Update the English and Korean pages together. The document-size gate limits this index so it cannot become a status ledger again.

## Related docs

| To learn about | Read |
|----------------|------|
| Physical service and package ownership | [Multi-Service Repository Layout](multi-service-repository-layout.md) |
| Module boundaries and dependency injection | [Project Structure](project-structure.md) |
| Service work packages and local-first sequencing | [Service Decomposition Execution Plan](service-decomposition-execution-plan.md) |
| Service promotion, data ownership, and rollback | [Service Graduation and Data Ownership](service-graduation-and-ownership.md) |
| Control-loop authority | [Architecture instructions](../../../.github/instructions/architecture.instructions.md) |
| Agent roles and permissions | [Agent Pantheon](../agents/agent-pantheon.md) |
