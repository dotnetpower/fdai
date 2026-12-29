# FDAI Release Hub (`lifecycle_rs/release-hub`)

Pure-Rust Axum server for the FDAI Release Hub (`fdai-release-hub`). It manages release manifests,
Ed25519 signatures, TUF metadata, channel curation (`DEV`, `RELEASE_CANDIDATE`, `RELEASE`),
capability recalls, Stencil definitions, and OCI v2 manifest endpoints, and serves the pre-built
Release Hub UI from `lifecycle_rs/release-hub/ui/dist`.

## Running locally

From the repository root, only the Rust stable toolchain (`cargo`) and `make` are required:

```bash
# Recommended Make target -> http://127.0.0.1:8022
make release-hub-up

# Or run directly with Cargo
cargo run --locked -p fdai-release-hub -- \
  --host 127.0.0.1 \
  --port 8022 \
  --static-dir lifecycle_rs/release-hub/ui/dist
```

Verify readiness from another terminal:

```bash
cargo run --locked -p fdai-release-hub -- --check
curl -sS http://127.0.0.1:8022/healthz
curl -sS http://127.0.0.1:8022/auth/config
```

In VS Code, run **Tasks: Run Task** -> `release-hub: serve (8022)`, or launch the full 9-service
Pure-Rust stack with `make rust-fullstack-up`.

## Configuration

| Flag or environment variable | Default | Purpose |
|------------------------------|---------|---------|
| `--host` / `FDAI_RELEASE_HUB_HOST` | `127.0.0.1` | Bind address (loopback by default). |
| `--port` / `FDAI_RELEASE_HUB_PORT` | `8022` | HTTP listening port. |
| `--static-dir` / `FDAI_RELEASE_HUB_STATIC_DIR` | auto-detected `lifecycle_rs/release-hub/ui/dist` | Static UI bundle directory. |
| `FDAI_RELEASE_HUB_STATE_PATH` | `.fdai/release-hub-state.json` | Local JSON state store path. |
| `FDAI_RELEASE_HUB_BLOB_CONTAINER_URL` | unset | Authoritative keyless Azure Blob catalog backend; takes precedence over file/PostgreSQL state. |
| `FDAI_RELEASE_HUB_BLOB_STATE_NAME` | `state/release-hub-state.json` | Existing authoritative state Blob. |
| `FDAI_RELEASE_HUB_BLOB_ALLOW_ANONYMOUS_LOOPBACK` | unset | Allows anonymous loopback HTTP fixtures only; remote storage always uses keyless identity and HTTPS. |
| `FDAI_ENTRA_TENANT_ID` / `FDAI_RELEASE_HUB_REMOTE_ORIGIN` | unset (`local-development`) | Enables remote-development Entra authentication when configured. |

When Entra variables are unset, Release Hub binds to loopback and responds with
`{"profile":"local-development"}` on `/auth/config`. No Azure login is required for local use.

With Entra variables set, every management request needs a Microsoft Entra token. The Hub then:

- Admits only the operators in `operator_ids` (`FDAI_HUB_OPERATOR_IDS`, or `auth.operator_ids` in
  `FDAI_HUB_REMOTE_CONFIG`; object id or sign-in name) when that list is set. Anyone else signs in
  but gets 403 `operator_not_allowlisted`. Every listed operator can publish, promote, and recall.
- Lets the people in `viewer_ids` (`FDAI_HUB_VIEWER_IDS`, or `auth.viewer_ids`) read, and
  answers 403 `viewer_read_only` to every other request. Someone in both lists is an operator.
  The serial registry opens only to people named in `FDAI_CUSTOMER_REGISTRY_ISSUER_IDS` (or
  `auth.serial_issuer_ids`) who are also operators or hold the Contributor or Owner role; the list
  of installed environments is open to every viewer.
- Records the identity verified from each request's token as the actor of that action.
- Refuses `/v1/auth/entra/login` and `/v1/auth/entra/logout` with 403
  `remote_local_session_disabled`. That self-declared session is for a loopback Hub only.

With Blob storage configured, the Hub hydrates the existing initialized state before catalog serving,
readiness, or automatic renewal. Invalid configuration, missing state, and failed reads never
fall back to an empty catalog or a local file. `/healthz` remains a liveness check; `/readyz`
returns 503 until hydration succeeds and the backend is available. Catalog writes wait for
Blob acknowledgement using the hydrated ETag. Conflicts return 409 without overwriting the
remote snapshot; failed writes make catalog serving and renewal unavailable until the Hub
restarts and reloads authoritative state. An uninitialized revision-zero empty snapshot is
not accepted as recovery state. Persisted extension metadata and existing audit-event fields
from older deployed Hubs are retained. Existing file and PostgreSQL paths are unchanged
when Blob is not configured. This does not change retained downloads, the installation storage
read endpoint, customer registration, or serial-management routes.

On **Deployment management > Customer installations**, the local HTTP Hub reads production
installation distribution grants through the authenticated `hub.msfdai.com` storage read API.
The current workstation's Azure CLI identity must already have Hub access. The browser receives
only a local session capability; production bearer tokens remain on the local server.
No Entra registration, selected subscription, storage firewall, or private DNS setting is changed.

The production `GET /v1/customer-installations/storage` API reads the configured
`FDAI_RELEASE_HUB_BLOB_CONTAINER_URL` and `FDAI_RELEASE_HUB_BLOB_STATE_NAME` (default:
`state/release-hub-state.json`) with the Hub's existing managed identity. It returns only the
stored `stencil_grants` projection, snapshot revision, and ETag. Private entitlement envelopes,
deployment requests, and signing keys are excluded. Registration is not evidence of deployment
success or a reported version. Reads never copy state into the local catalog or write a Blob.
Missing state, identity, permission, or connectivity is an explicit error, not an empty result.
The HTTPS operator enrollment and serial-management screen remains unchanged.

Serials need no database. Without PostgreSQL the registry is `customer-installations.json`, next to the
state Blob or the state file and apart from the catalog. See
[Enable the customer installation registry preview](../../infra/release-hub/README.md#enable-the-customer-installation-registry-preview).

The same page lists **Installed environments** from `GET /v1/installation-reports`. Installers and updaters
send these reports with `POST /v1/installation-reports`, without an account. They are stored apart from the
catalog: in `installation-reports.json` next to the state Blob, or next to the state file. An updater adds
`installation` and `status` to `GET /v1/catalog/export`, and the last status code is kept in the same entry. See
[See installed environments](../../docs/roadmap/deployment/hub-image-deployment.md#see-installed-environments).

## Retaining CLI downloads

Keep previously published versioned archives in `FDAI_RELEASE_HUB_BIN_DIR` when
deploying a new Release Hub image. The downloads index lists each retained
version separately. A versioned URL serves only that release; the unversioned
target and current checksum manifest still use the version selected for the tool.
For `fdai-log-win`, preserve the original ZIP bytes and the latest
`fdai-log-win.version` marker. Don't rebuild old binaries or change the marker
when restoring a historical link.

The Release Hub image doesn't include `fdai-log-win`, because a binary built with the
image is unsigned and isn't scanned. To publish it, stage a qualified, signed build in
`FDAI_RELEASE_HUB_BIN_DIR` as described in the
[`fdai-log-win` README](../../tools_rs/fdai-log-win/README.md#4-initial-release-signpath-application--deploying-to-hubmsfdaicom).

## Developing the Release Hub UI

Pre-built static assets live in `lifecycle_rs/release-hub/ui/dist`, so you don't need Node.js just
to run the server. If you modify TypeScript or Preact files under `lifecycle_rs/release-hub/ui/`:

```bash
npm --prefix lifecycle_rs/release-hub/ui ci
npm --prefix lifecycle_rs/release-hub/ui run build
```

For Vite hot-reload on `http://127.0.0.1:5291` (which proxies `/v1`, `/healthz`, and `/auth` to
`http://127.0.0.1:8091`), start Release Hub on port `8091` and run Vite in a second terminal:

```bash
cargo run --locked -p fdai-release-hub -- --host 127.0.0.1 --port 8091
npm --prefix lifecycle_rs/release-hub/ui run dev
```

## Real OCI Digest Binding & Existing Installation Upgrades

- Upload real built OCI manifests via `PUT /v2/fdai/{component}/manifests/{semver}` (or pass `--release-version <semver> --release-hub-url <url> --publish-release-hub` to `scripts/deployment/azure/deploy-console-azure.sh`).
- `POST /v1/stencils/compose` resolves component digests in strict order: explicit `image_digests`, uploaded OCI manifests for `{component}@{release_version}` / `{component}@latest`, and seed fallback only when no real upload exists, reporting exact `image_provenance` and `all_real_digests_bound`.
- Lifecycle Hub embeds digest-pinned `target_images` and `target_schema_revision` into Ed25519-signed upgrade Plans, and `fdai-agent reconcile` / `fdai-agent daemon` verifies signatures, runs dry-run + rollout + independent health observation + automatic tested rollback, and posts signed reports back to Lifecycle Hub.

## Testing

```bash
cargo test --locked -p fdai-release-hub -p fdai-hub -p fdai-agent
npm --prefix lifecycle_rs/release-hub/ui test
```

## Related docs

- [Local Development Quickstart](../../docs/user-guide/local-development-quickstart.md)
- [Hub lifecycle operator guide](../../docs/runbooks/hub-lifecycle-operator-guide.md)
- [Legacy design notes and protocol boundaries](../../lifecycle/release-hub/README.md)
