# Shared Contract Runtime

This reference describes the contracts that the Rust services share, and the contract files that the earlier Python
version left.

> **Current state (checked 2026-12-27):** The shared code is the Rust package `crates/contracts/fdai-contracts`. The
> Python package `fdai_service_contracts`, with its semantic-turn messages, contextual selection, logical topics, and
> version matrix, was removed. Its description is in [the version before the Rust correction](https://github.com/dotnetpower/fdai/blob/236701bc117adc5858dcdcfc376e782ce4c2abbe/docs/reference/shared-contract-runtime.md).

## What the Rust services share

| Contract | File |
|----------|------|
| Digests and canonical JSON | `crates/contracts/fdai-contracts/src/digest.rs` |
| Settings that an operator can save, and which values count as secrets | `crates/contracts/fdai-contracts/src/runtime_settings.rs` |
| Kubernetes observer messages | `crates/contracts/fdai-contracts/src/aks_outbound_connector.rs` |
| Change requests, windows, and templates | `crates/contracts/fdai-contracts/src/change_management.rs` |
| Security controls and signals | `crates/contracts/fdai-contracts/src/subscription_security.rs` |
| Names and identities of Azure resources | `crates/contracts/fdai-contracts/src/azure_naming.rs`, `crates/contracts/fdai-contracts/src/azure_identity_manifest.rs` |
| Menu of the Console | `crates/contracts/fdai-contracts/src/console_menu_catalog.rs` |

The services build from one workspace, so a changed contract is checked when they compile. The 15 agents run in one
process and exchange events through PostgreSQL (`services_rs/core-control-plane/src/agent_runtime/store.rs`), not
through shared broker topics.

## Execution venue

`FDAI_EXECUTION_VENUE` says where a service runs. `deployed` makes saved settings use the rules of a deployment, and
`local` allows the shortcuts of a developer machine. Each service reads the variable itself. No shared table of
features for each venue exists.

## Files of the Python version

The JSON schemas under `crates/contracts/fdai-contracts/assets/` came from the Python package. No Rust service loads
them. They aren't a promise about the messages that the Rust services exchange.

**Not built in the Rust version:** the semantic-turn request and result, the server-issued selection token, the
notification delivery receipt, the shared assessment topic, and the check of one release against the previous one.

## Related docs

| To learn about | Read |
|----------------|------|
| Repository ownership | [Code Map](../roadmap/architecture/code-map.md) |
| Shared package source | [Service contracts](../../crates/contracts/fdai-contracts/src/) |
