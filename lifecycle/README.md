# FDAI Lifecycle

This directory holds documentation and sample data for the
[Hub-managed lifecycle](../docs/roadmap/deployment/hub-managed-lifecycle.md), the third FDAI
installation path. A Lifecycle Hub decides which Release each installation should run, and a
lifecycle agent beside each installation verifies and applies that decision.

The runtime implementation is Pure Rust and lives under [`lifecycle_rs/`](../lifecycle_rs/)
(see [ADR 0005](../docs/roadmap/architecture/decisions/0005-pure-rust-runtime-cutover.md)). The
former Python packages (`lifecycle/hub/src/fdai_lifecycle_hub/`, `lifecycle/agent/`,
`lifecycle/release-hub/src/fdai_release_hub/`, `lifecycle/Dockerfile.hubs*`) were removed in that
cutover. These components aren't installation services; each one is a standalone crate with its
own tests.

## Layout

| Path | Purpose | Story |
|------|---------|-------|
| [release-hub/](release-hub/README.md) | Release Hub docs; code in [`lifecycle_rs/release-hub/`](../lifecycle_rs/release-hub/README.md) (`fdai-release-hub`): vendor manifest publication, signing, channel curation, recall, and a separate UI | #1945 |
| [hub/](hub/README.md) | Lifecycle Hub docs and `samples/`; code in [`lifecycle_rs/hub/`](../lifecycle_rs/hub/README.md) (`fdai-hub`): computes, signs, and serves Lifecycle Plans, and records execution reports | #1949 |
| `lifecycle_rs/agent/` | Lifecycle agent (`fdai-agent`): polls the Hub, verifies Plans, and reports dry-run results | #1951 |
| `lifecycle_rs/manager/` | Lifecycle manager (`fdai-manager`) | |
| `deploy_rs/Dockerfile.hubs.rust` | Container image targets for `release-hub`, `lifecycle-hub`, and `lifecycle-agent` | |

Shared Plan, Release, and constraint checks stay in
[tools_rs/fdai-deployment-cli/](../tools_rs/fdai-deployment-cli/src/) until the `lifecycle-contracts`
extraction in Lifecycle I1.

## Testing

Run one component's tests from the repository root:

```bash
cargo test -p fdai-hub
cargo test -p fdai-release-hub
cargo test -p fdai-agent
```

### Lifecycle loop

The former Python end-to-end loop suite (`lifecycle/tests/`, run with `pytest`) was retired with
the Python packages. Its scenarios (unsigned Release rejection with `release_signature_missing`,
`plan_audience_mismatch`, `plan_sequence_stale`, and `maintenance_window_unavailable`) do not yet
have a single Rust end-to-end equivalent; use the per-crate tests above.

The Hub and the agent compare the reported-state digest as an opaque value that the installation
supplies. The Hub doesn't derive it from the snapshot content.
