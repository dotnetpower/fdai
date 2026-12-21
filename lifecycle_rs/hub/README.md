# FDAI Lifecycle Hub (`lifecycle_rs/hub`)

Pure-Rust Axum server for the FDAI Lifecycle Hub (`fdai-hub`). It provides the local and managed
fleet UI, the 4-step Azure Setup Wizard (`/setup`) with 2x2 same-region runtime/database planning
and 3-tier enterprise resource naming, and signed installation enrollment and upgrade workflows.

For step-by-step installation across a local PC, an Azure Linux VM (via SSH or Bastion tunnel), or
an always-on Azure service, see [Lifecycle Hub Get Started](../../docs/user-guide/lifecycle-hub-get-started.md)
([Korean](../../docs/user-guide/lifecycle-hub-get-started-ko.md)).

## Running locally

From the repository root, only Rust stable (`cargo`) and `make` are required:

```bash
# Safe dry-run verification mode -> http://127.0.0.1:8021
make lifecycle-hub-up

# Live Azure deployment mode -> http://127.0.0.1:8021/setup
FDAI_BOOTSTRAP_EXECUTE=1 FDAI_BOOTSTRAP_REGION=koreacentral make lifecycle-hub-up
```

Verify readiness from another terminal:

```bash
cargo run --locked -p fdai-hub -- --check
```

## Key routes

| Path | Purpose |
|------|---------|
| `/` and `/deploy` | Lifecycle Hub fleet UI and Deploy Center |
| `/setup` | 4-step Azure Setup Wizard (runtime, DB, org prefix, enterprise naming preview, dry-run/live deploy) |
| `/setup/api/naming/preview` | Server-side ARM validation and full pre-creation resource name preview |
| `/healthz` | Liveness endpoint |

## Developing the Lifecycle Hub UI

Pre-built static assets live in `lifecycle_rs/hub/ui/dist` and are embedded into the `fdai-hub`
binary at compile time. You only need Node.js if you edit files under `lifecycle_rs/hub/ui/` or
`lifecycle_rs/hub/assets/fdai_lifecycle_hub/setup_ui/`:

```bash
npm --prefix lifecycle_rs/hub/ui ci
npm --prefix lifecycle_rs/hub/ui run typecheck
npm --prefix lifecycle_rs/hub/ui test
npm --prefix lifecycle_rs/hub/ui run build
```

## Running Rust tests

```bash
cargo test --locked -p fdai-hub
```
