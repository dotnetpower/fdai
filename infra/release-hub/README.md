# Release Hub deployment

Deploy the vendor's Release Hub as its own bundled UI/API and either a private PostgreSQL
Flexible Server or an opt-in state file (`database = null` with `replicas = { min = 1, max = 1 }`) on an Azure
Files share mounted into the Container App.
This root doesn't deploy Lifecycle Hub or FDAI, and takes no customer Hub input.

The opt-in state share uses a private file endpoint, GZRS replication, infrastructure encryption,
and seven-day soft-delete retention. Public access and local users are disabled. The Container
Apps Azure Files mount requires an account key; its explicit, resource-scoped scanner exception
does not enable public access or trusted-service bypass. SAS lifetimes are capped at one hour.
These are local configuration and mock-plan guarantees, not live deployment evidence.

## Files

| Path | Purpose |
|------|---------|
| `main.tf` | Vendor product selection, provider, backend and outputs |
| `variables.tf` | Deployment-specific network, capacity, registry and optional login inputs |
| `tests/standalone.tftest.hcl` | Offline mock plans for this product |
| `../modules/hub-service/` | Shared resource implementation, instantiated for this product only |

Use the same root for development and production with separate private input files and backend
state locations. The default native local backend requires an explicit absolute private state
path; remote backend selection is a reviewed Terraform override, not an environment flag.
The `release` internal token is a product, not a release channel or environment.
An existing registry is an input; this root doesn't adopt or create it.

The checkout can omit `.terraform.lock.hcl`; `terraform init` creates the provider lock file
before planning. The base stack's no-Azure-AD ownership check always scans Terraform source
and also checks the provider lock file when it is present.

## Deployment

Follow the [single-product procedure](../modules/hub-service/README.md) with:

```bash
ROOT=infra/release-hub
TARGET=release
```

For an existing running Hub, follow the
[staged upgrade procedure](../modules/hub-service/README.md#upgrade-an-existing-running-hub).
Keep `image` on the new candidate and temporarily set `app_image` to the approved existing
serving digest. After verified migration, set `app_image=null` to activate the candidate.
Omitting `app_image` preserves the existing single-image behavior.
Optional `custom_domain` binds a public HTTPS subdomain and optional Azure DNS records while
updating the runtime origin and probe `Host` headers.

Login is optional for process startup. Without `operator_auth`, management APIs return 503 and
the UI explicitly shows unavailable functionality. Anonymous management API policy is deferred,
not a blocker for independent startup/UI preparation. A later UI/readiness-only deployment
requires separate explicit authorization and isn't acceptance of anonymous management functionality.
This change has local evidence only, not an Azure deployment receipt.

### Catalog export and freshness

Lifecycle Hubs pull the signed catalog export from `GET /v1/catalog/export`. The Release Hub
never pushes to a customer installation. By default the request needs a bearer token for a
service identity that `operator_auth.service_object_id` admits.

| Input | Effect |
|-------|--------|
| `operator_auth.public_catalog_export = true` | Serves the signed, content-free export without a bearer token, so a Lifecycle Hub can use `access = "anonymous"`. Omitted or `false` keeps token-required access. Only the Release Hub accepts it. |
| `timestamp_renewal_check_seconds` | Automatically renews the freshness of already published content. `0` (default) disables it; otherwise `60` to `3600`. It publishes no new content. |
| `catalog_roles` | Serves signed TUF snapshot and timestamp metadata at `GET /v1/catalog/metadata`. Optional `timestamp_ttl_seconds` (`3600` to `604800`, default `86400`) and `snapshot_ttl_seconds` (`3600` to `5184000`, default `604800`, never shorter than the timestamp). Needs the `catalog_snapshot_key` and `catalog_timestamp_key` secret versions, separate from `signing_key`. With roles, renewal re-signs only the timestamp. |

Set `public_catalog_export` only when the export carries no content you need to protect. The
signature protects integrity, not confidentiality. Without it, a Lifecycle Hub configured for
`access = "anonymous"` can't read the export. Each new field is written to the Hub configuration
only when set, so an older image keeps parsing an unchanged configuration. Adoption settings
(`review` or `auto`, and their expiring authorization) belong to each
[Lifecycle Hub deployment](../lifecycle-hub/README.md#pull-only-catalog-adoption).

## Resolve the Release public key by serial

Set `FDAI_RELEASE_HUB_SERIAL_ORIGIN` to the Hub's exact origin and
`FDAI_RELEASE_HUB_SERIAL_SIGNING_KEY_FILE` to a dedicated Ed25519 private key in PKCS#8 DER
format. For a local Hub, the origin is `http://127.0.0.1:8022`. Keep this key separate from the
existing Release signing key and from production signers.

With both inputs configured, restart the Hub and request `GET /v1/catalog/public-key`. The
response retains the existing public PEM and includes a `serial_binding` with a signature.
Request `GET /v1/catalog/public-key?serial=<serial>` to retrieve that active binding by serial.
Verify it against an independently provisioned serial signer's public key, not against the
Release PEM in the response. The serial identifies a public key; it isn't a customer
installation code or an entitlement.

## Enable the customer installation registry preview

The workspace header identifies the current data source. From a loopback Release Hub, select
**Open production Hub** to visit `https://hub.msfdai.com`. The production Hub has no link back to
a local Hub, because most people who sign in there don't run one. Catalogs, customer records, and
sign-in sessions remain separate. Opening the other Hub doesn't copy data or send credentials to
another origin.

The **Deployment management > Customer installations** screen separates installation enrollment
and reported-version history from self-reported deployment requests. The registry needs no
database: without PostgreSQL, the Hub keeps it in `state/customer-installations.json` in its Blob
container, or next to its state file. Every write carries the ETag that it read, so several Hub
replicas can issue and revoke at the same time without losing a record. The document holds the text of
each serial, only the digest of each installation credential, and an entry for every change with the
person who made it.

With PostgreSQL, apply the schema with
`fdai-release-hub --migrate-customer-installations` in the Release Hub's approved database
environment. This idempotent command uses `FDAI_RELEASE_HUB_DATABASE_URL`; it doesn't select a
generic or local runtime database as a fallback. Run it before enabling access to the registry.

The preview requires the configured HTTPS origin, Entra, and the people who may issue serials. Name
them by Entra object ID in `operator_auth.serial_issuer_ids`, or in the
`FDAI_CUSTOMER_REGISTRY_ISSUER_IDS` variable, which wins when both are set. A named person may issue,
list and revoke serials when they are also in `operator_ids` or hold the Contributor or Owner app
role. Nobody can issue while the list is empty. A serial stays
valid until it is redeemed or revoked. The list shows it in full to the issuers; with PostgreSQL it appears once,
and the list retains only its suffix. An enrolled installation can send
version and image-digest observations with its own credential and bound tenant and subscription.
The history is attributed to that installation, not independently verified Azure ownership.

The Lifecycle Hub setup form and direct Console installer support optional serial enrollment.
Configured manual and scheduled update checks can report a fresh signed workload observation.
Enrollment doesn't mint or activate an entitlement, and existing public catalog and signature
checks don't change. New registered installs additionally require the independently trusted
`FDAI_CUSTOMER_RELEASE_PUBLIC_KEY_B64` to pin the channel catalog, manifest and initial workload
images. If the signed manifest omits the OCI registry, set a separately approved
`FDAI_CUSTOMER_RELEASE_REGISTRY`; imports remain digest-pinned. The registered install preview
supports managed PostgreSQL. Run from the signed release's exact source checkout with unchanged
migrations. The serial isn't a source of public-key trust.
See [Customer installation serial design](../../docs/roadmap/deployment/hub-managed-lifecycle-entitlement.md#customer-installation-serial).

## Signed catalog roles

The current Release Hub signs its catalog with the development signing key. It doesn't include the
`root` ceremony commands or a way to install a signed root, and it doesn't read the snapshot and
timestamp keys. Leave `catalog_roles` unset.
[Signed catalog roles](../../docs/roadmap/deployment/lifecycle-releases-and-channels.md#signed-catalog-roles-in-the-hubs)
describes the design.

## Existing installations

Don't apply this root over existing resources with an empty state. First follow the backed-up,
product-specific [ownership transfer](../modules/hub-service/README.md#existing-state).
The existing `infra/hubs-development` root remains unchanged for its current owners.

## Related docs

| To learn about | Read |
|----------------|------|
| Vendor release contracts | [Lifecycle Releases and Channels](../../docs/roadmap/deployment/lifecycle-releases-and-channels.md) |
| Lifecycle architecture | [Hub-Managed Lifecycle](../../docs/roadmap/deployment/hub-managed-lifecycle.md) |
