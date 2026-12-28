# FDAI Lifecycle Hub (`lifecycle_rs/hub`)

Pure-Rust Axum server for the FDAI Lifecycle Hub (`fdai-hub`). It provides the local and managed
fleet UI, the 4-step FDAI Setup Wizard (`/setup`) with 2x2 same-region runtime/database planning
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

## Version

`version` in `Cargo.toml` starts a version line, such as `0.2.0`. The last number goes up by one for
each later commit, so each new build of `main` has a higher version, and two builds of the same
commit have the same version. The UI shows it with the commit, for example `v0.2.7 (1e38e20f)`.
To start a new line, change only `version` in `Cargo.toml` (and `Cargo.lock`).

Builds in a git checkout find the version themselves. An image build has no git history, so pass it:

```bash
docker build -f deploy_rs/Dockerfile.hubs.rust --target release-hub \
  --build-arg "FDAI_HUB_BUILD_VERSION=$(scripts/build/hub-version.sh)" \
  --build-arg "FDAI_BUILD_SHA=$(git rev-parse HEAD)" .
```

To publish a Hub image, run the `hub-image-publish` workflow on `main` instead. It builds, scans, pushes and signs
the image, and shows its digest in the run summary. It doesn't deploy the image. An image built by hand has no
signature:

```bash
gh workflow run hub-image-publish.yml -f image=release-hub
```

## Key routes

| Path | Purpose |
|------|---------|
| `/` and `/deploy` | Lifecycle Hub fleet UI and Deploy Center |
| `/setup` | 4-step FDAI Setup Wizard (runtime, DB, org prefix, enterprise naming preview, dry-run/live deploy) |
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
