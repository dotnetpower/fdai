---
title: Operator Console Module Map and Boundaries
---
# Operator Console Module Map and Boundaries

This document says which part of the source code owns which part of the Console, and what each part may
depend on.

> **Current state (checked 2026-12-27):** This is the map of the Rust code. The earlier map described
> Python modules that were removed; it is in
> [the version before the Rust correction](https://github.com/dotnetpower/fdai/blob/236701bc117adc5858dcdcfc376e782ce4c2abbe/docs/roadmap/interfaces/operator-console-module-map.md). The file
> [`operator-console-module-inventory.json`](operator-console-module-inventory.json) also lists only those
> removed modules. Keep it as history and don't use it as a guide.

## The programs

| Program | Source | What it does |
|---------|--------|--------------|
| Console (`fdai-console-v1`) | `console_rs/` | Serves the pages, their data, and the chat. Reads PostgreSQL itself. |
| Operator service | `services_rs/operator-service/` | Writes chat answers, handles Slack, and offers a small HTTP API. |
| Core | `services_rs/core-control-plane/` | Runs the agents and observers and takes alert and approval work from the Console. |
| Document services | `services_rs/document-ingestion-api/`, `services_rs/document-processing-worker/` | Accept documents and read their text. |
| Knowledge service | `services_rs/system-knowledge-service/` | Knowledge search. |
| Isolated executor | `services_rs/isolated-executor/` | The only program that changes Azure resources. The Console has no identity for it. |

`console/` still holds an older web client in TypeScript. The Rust services don't serve it, and most of
the routes that it calls don't exist.

## Console source map

| Path | Owns |
|------|------|
| `console_rs/src/main.rs`, `console_rs/src/lib.rs` | Start, stop, and the full set of routes. |
| `console_rs/src/access_gate.rs` | Sign-in and roles for every page and data route. |
| `console_rs/src/mutation_auth.rs` | The one check that every writing route uses. |
| `console_rs/src/request_guard.rs` | Refuses writes from other sites and sets the script policy of pages. |
| `console_rs/src/upstream.rs` | Calls to the Operator service. |
| `console_rs/src/domains/service_bridge.rs` | Calls to Core, the document service, and the knowledge service. |
| `console_rs/src/domains/` | One folder for each menu: `overview`, `operations`, `agents`, `governance`, `evidence`, `settings`, `labs`, and `chat`. |
| `console_rs/src/repos/` | The database statements for the same menus. |
| `console_rs/templates/`, `console_rs/assets/` | Page templates, styles, and scripts. |
| `console_rs/src/domains/agent_gateway/` | The MCP server and the agent-to-agent endpoint. |

A route file in `domains/` checks the request and shapes the reply. SQL belongs in `repos/`. A value that
wasn't measured is reported as `not-measured`, never as zero.

## Operator service source map

| Path | Owns |
|------|------|
| `services_rs/operator-service/src/slack_bidirectional_gateway.rs` | Slack messages, commands, buttons, and alerts. |
| `services_rs/operator-service/src/slack_channel_formatter.rs` | The text layout for Slack and Teams. |
| `crates/adapters/fdai-http-runtime/src/axum_server/` | The HTTP routes, including `POST /chat/stream`. |
| `crates/adapters/fdai-http-runtime/src/live_infra/` | Its database reads. |
| `crates/adapters/fdai-http-runtime/src/runtime_settings_store.rs` | Saved settings and secrets. |

Files under `src/migrated/` in the services were translated from Python by a machine. They return fixed
placeholders. Don't treat a route or a name there as a working feature.

## Shared crates

| Crate | Owns | Uses these FDAI crates |
|-------|------|------------------------|
| `crates/contracts/fdai-contracts` | Shared data shapes and settings | none |
| `crates/core/fdai-domain-core` | Rules and checks without outside calls | contracts |
| `crates/core/fdai-agents` | The fixed facts about the fifteen agents | none |
| `crates/ports/fdai-ports` | Interfaces to outside systems | contracts, domain core |
| `crates/adapters/fdai-adapter-cloud` | Azure and Azure OpenAI | contracts, domain core, ports |
| `crates/adapters/fdai-adapter-postgres` | PostgreSQL | ports |
| `crates/adapters/fdai-http-runtime` | The HTTP server that services share | contracts, core, and the adapters |

## Dependency rule

Contracts and core crates must not use an adapter or a service. Cargo already refuses a circular
dependency, but no separate check stops somebody from adding an adapter to a core crate. A reviewer has to
look at the `Cargo.toml` files.

## Boundary invariant

- Chat text and model output never become permission to act.
- A page asks for a change through the endpoint of that feature. The endpoint checks the role and, where
  needed, asks another person.
- Only the isolated executor changes managed resources, and only after the approval.
- The database identity of the Console may write only when database writes are allowed for it.

## Related docs

| To learn about | Read |
|----------------|------|
| Delivery status and remaining work | [Implementation ledger](../../roadmap-implementation/interfaces/operator-console-module-map.md) |
| Console framing, settings, operations, RBAC, and safety | [Operator Console](operator-console.md) and [Console Operations](console-operations.md) |
| Runtime model and DI seams | [Operator Console runtime model](operator-console-runtime-model.md) |
| Durable channel delivery | [Durable conversation delivery](durable-conversation-delivery.md) |
