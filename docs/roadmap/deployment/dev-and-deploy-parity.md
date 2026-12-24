---
title: Runtime Parity - Authoritative Local Development and Test Fixtures
---
# Runtime Parity - Authoritative Local Development and Test Fixtures

> **Pure-Rust runtime cutover:** Per [ADR-0005](../architecture/decisions/0005-pure-rust-runtime-cutover.md), both local and deployed runtimes execute Pure-Rust Axum binaries (`make console-v1-up`, `make release-hub-up`, `make lifecycle-hub-up`, `make rust-fullstack-up`, `deploy_rs/Dockerfile.distroless`) with plain SQL migrations under `migrations/` and `cargo test --workspace` / `fdai-xtask` verification.

The explicit `lifecycle: serve example hub (8090)` and
`lifecycle: serve example release hub (8091)` VS Code tasks preview already prepared local
Lifecycle Hub and Release Hub state under `~/.local/state/fdai/lifecycle-preview`.
Both CLIs bind only to `127.0.0.1`. These optional singleton tasks do not join Console full-stack
startup, initialize signing keys, select a deployment, or grant execution authority.

[GitHub knowledge sources](../../runbooks/knowledge-github-sources.md) use the same Operator
routes, Owner revalidation, revision checks, credential references, and bounded Core reader
locally and when deployed. Operator reads the existing repository ledger without GitHub
credentials or broad Knowledge access. Anonymous public access never borrows a configured token;
private access requires the deployment GitHub App. Missing prerequisites remain unavailable or
pending, not fixture-backed connections. Source verification never indexes content or enables scans;
an authenticated installed lifecycle remains distinct from test and public-provider evidence.

Both local and deployed profiles route Operator post-turn review through `operator.post-turn-review.requests` before Core Bragi writes the Pantheon topic.
**Goal**: automated tests remain deterministic and secret-free, while the default local and deployed runtime is the same headless observation-first SRE Agent. Explicit Console sessions show authoritative Azure state only when the read-only Console and enterprise identity add-ons are selected. Azure deployment uses the **deployer's permissions and region catalog to select provisioned resources**. The separate `docs site: serve (4321)` task previews public documentation on loopback only; it starts no backend or channel edge and grants no runtime authority. Three truths hold at the same time:
- **Automated-test truth**: pytest and committed mocks may bind deterministic fakes. They use an explicit test-fixture builder and never represent observed Azure state.
- **Full-stack local truth**: `Console Web: Full Stack` is an explicit add-on profile. It uses browser Entra sign-in with the same App Role checks as deployment. The default headless profile needs no tenant id, browser secret, Graph permission, HIL channel, or executor binding. Azure CLI supplies read-provider credentials only. Missing sources render unavailable or explicitly empty; the Console never substitutes generated examples.
- **Deploy truth**: `terraform apply` provisions the Azure-side realizations of the CSP-neutral contracts. The **LLM subset is deployer-scoped**: the bootstrap resolver queries the deployer's identity against the target region's catalog, provisions **only what the deployer has permission to create**, and records the resolved `{capability → deployment}` mapping plus resolver input provenance in the artifact. Independently deployed services retain two inactive revisions so a protected apply can preserve both the pre-apply current revision and an exact last-ready rollback baseline. Core safeguard evidence binds the exact deployed source revision, isolated execution admits legacy unbound commands only through an explicit authority-cutover transition that defaults off, and recovery effect intake accepts only the configured Heimdall observer identity after the typed agent relay. The isolated public `dev` path may bind the verified Azure CLI human as its Terraform management principal, while protected paths retain the stable deploy UAMI and runtime execution stays on separate identities. VS Code terminals prepend the user-owned `~/.local/bin` so the checksum-pinned `azd` bootstrap is discoverable without changing system paths or granting authority.
Disposable scenario cleanup preserves the same authority split. `destroy-plan` runs in the
`plan-only` environment, renders the exact delete addresses with
`terraform plan -destroy -refresh=false`, and grants no temporary deployment or network authority.
Only a separate reviewed `destroy` request with the exact confirmation can acquire bounded
authority and apply a destroy plan. A plan-only result never authorizes mutation.
For compute-only fault rehearsals, the scenario lab also supports `data_services_enabled = false`
with `runner_vnet = null` and `SCENARIO_LAB_KUBELOGIN_LOGIN_MODE=azurecli`, omitting the private
MySQL, Azure OpenAI, and runner VNet peering dependencies while keeping the full profile as the
default.
All profiles share **one control path**: only composition-root adapters and credentials differ ([project-structure.md § Customization via Dependency Injection](../architecture/project-structure.md#customization-via-dependency-injection)). Local and deployed profiles also load the same pinned semantic hard bounds for LLM routing and incident detection; only the active versioned configuration value may differ within those bounds, and neither profile can derive authority from the declaration. Its reviewed docstring records the existing boundary and does not create a runtime, change state ownership, or allow fixtures. The shared authenticator carries a bounded verified username into the IAM display projection for both browser Entra and local Azure CLI identities; authorization continues to use only the stable `oid` and verified App Roles. Adding a real Azure client is a fork-side injection; it MUST NOT edit `core/`. Teams Workflows follows the same parity rule: the local Operator Service encrypts the URL with domain-separated key material and stores only ciphertext, while deployment writes a versioned Key Vault secret through a dedicated managed identity scoped to that secret. Both modes verify the stored version before testing and return only secret-free metadata. Saving remains separate from explicit local or deployed A2/A4 activation. The standard `console: prepare full stack` task makes the local profile's activation decision explicitly through `FDAI_LOCAL_TEAMS_NOTIFICATION_ACTIVATION=1`; direct script users remain inactive by default. The runtime-environment cache binds this value and the optional Kubernetes lifecycle flag into its digest, so changing either input always regenerates the environment.
The independent operational evidence verifier follows the same parity rule. Local execution stays loopback-only, while deployment renders a separate internal workload with a dedicated non-executor identity, caller authentication, executor-anchor preflight, and own-role readback before startup.
Inventory invalidation uses the same read path in both profiles. Core commits normalized observations before the Operator role reads a SELECT-only watermark. The authenticated SSE contains no Resource or provider payload, and the Console re-reads the same bounded instance projection. Local and deployed profiles differ only in the configured Azure identity and network route. Cross-origin stream replay admits the authenticated `Authorization` and bounded `Last-Event-ID` headers without widening allowed origins, methods, or credentials.
The shared Operator data-source manifest also assigns the three Assurance Twin read routes to the same service-local projection in both profiles. This ownership reports an explicit unavailable reason when PostgreSQL isn't configured and doesn't change WARA, cost-governance, or other route authority. Both profiles use the focused outbox lifecycle facade to start the retry-safe Incident intervention worker only when PostgreSQL and the event bus are configured; the same readiness check blocks service readiness if that worker stops, without granting the Console or Operator API execution authority. The trusted recovery observer identity is an unconditional Core service binding and never depends on optional Teams approval configuration.
The WAF and CAF assessment consumer follows the same parity rule. Local and deployed Operator profiles consume the same logical topic, validate the same immutable snapshot, and write the same PostgreSQL projection. The protected live-validation workflow is deliberately audit-only because the deploy runner has no assessment sender role; its artifact never substitutes for an Operator projection. Both profiles retain the existing adapters facade for credential construction, without changing venue selection. Post-turn review uses the same logical `object.post-turn-review` envelope locally and when the semantic transport is configured; local mechanics evidence still does not replace deployed restart or transport receipts.
AKS fleet inventory uses the same exact managed-cluster ARM identities and Core-owned lifecycle coverage migration in both profiles; deployment grants its read identity only at those managed-cluster resources. Its review list verifies each durable key against the body's exact opaque review identity, and the Console renders every usable posture scope while labeling withheld rows as unavailable rather than as an empty ledger. Governed cohort import follows the same parity rule: tests use normalized synthetic fixtures, while deployment caps each batch at 1,000 observations, binds observation digests to the batch and exporter workflow, and verifies idempotent replay in private PostgreSQL; the artifact cannot choose arm, revision, protocol, origin, admission, or authority, and empty arm allowlists trust no exporter until its workflow and policy entry land together.
Cost Governance disclosure delivery follows the same parity rule. Both profiles persist one content-free authorized receipt before returning cost data, block the response when audit persistence fails, and keep the immutable receipt behind the same 400-day retention, 30-day purge grace, legal-hold, and tombstone contract. Cost analytics also uses one scheduled contract: local execution uses only the operator's existing Azure CLI read identity after explicit source enablement, deployment uses the dedicated read-only managed identity, and both persist the same bounded run receipt and analytics snapshot. A current partial tick or failed refresh with a current retained snapshot satisfies degraded process readiness while missing facets and refresh failure remain explicit; a missing or stale snapshot remains unready and never selects Sample data. The scheduled job never creates a `DecisionCase`, approval, or execution request. Local fixtures never become live W7 evidence.
Console-governed stewardship candidates use the same durable StateStore records and Saga audit in local and deployed venues. Only the optional GitOps adapter needs provider credentials.

## Audit - What Works Local, What Needs Azure
Test-context commands reuse the same durable-outbox facade and readiness dependency in local and deployed profiles. Import grouping grants neither fixture activation nor execution authority.
Local preparation requires OPA before dependency or provider work; VS Code task terminals include `~/.local/bin` for user-installed tools. When a model artifact is selected, preparation writes its exact `LLM_RESOLVED_MODELS_SHA256` into the Operator environment; startup rejects a missing pin or changed artifact. Local Console preparation never initializes or reads Terraform state. It verifies the explicit `FDAI_LOCAL_RESOURCE_GROUP` in the active Azure CLI subscription and may read that one server-owned setting from the gitignored `console/.env.local`; duplicate keys fail closed, and the scope participates in the environment cache digest. After a successful run, preparation may reuse the prior owner-only generated scope. PostgreSQL and Redpanda stay local. A development operations gateway is bound only when exactly one scoped Function App resolves, and its audience is extracted from the validated private `VITE_MSAL_API_SCOPE` shared with the local Operator Service. The local Console receives no executor identity, and durable promotion evidence, applicable human approval, safeguards, and independent effect verification remain mandatory for Azure changes. HTTP liveness and `pantheon_ready` alone do not prove consumer readiness or successful conversation inference.

Local PostgreSQL tuning is a development-only setting and has no deployed counterpart. The runtime container compresses WAL with zstd, caps WAL at 512 MB, and gets a 256 MB `/dev/shm`; Azure Database for PostgreSQL keeps its managed parameters. The storage runbook owns the details.
Snapshot as of 2026-07-21. "Automated test" means pytest or a committed mock invoked by the test runner. "Full-stack local" means the VS Code compound launch using browser Entra for the operator and the current Azure CLI context for server-side Azure adapters. Test fixtures are never enabled by that launch profile. [Deployed AKS credentials](runtime-deployment-profiles.md#identity-and-secrets) use explicit federation; Container Apps retains attached MI and may bind Thor's isolated Executor only through the default-off exact Kubernetes API and public-CA contract owned by [Runtime Deployment Profiles](runtime-deployment-profiles.md#attached-identity-kubernetes-authentication). This binding cannot grant roles or change local authority. Local venue policy, event/role/approval boundaries remain unchanged, and mocked token tests are not live federation or permission evidence.
### Fully working in automated tests (no Azure needed)
| Subsystem | Local backend | Notes |
|-----------|---------------|-------|
| T0 deterministic engine | `opa` binary + Rego policies + rule catalog | 100% offline; the CI parity gate proves this |
| Rule catalog loader + shadow eval pipeline | filesystem YAML | no cloud calls |
| Risk gate + promotion registry | in-memory `ActionPromotionRegistry` | seam swappable |
| Executor + resource lock | in-process | fixture-only; never an interactive executor |
| Audit + T2 recovery state | `InMemoryStateStore` (hash-chain verified) | prod backend = Postgres; the same receipt and route keys feed deterministic chat reads |
| Event ingest + trust router | in-process | no bus wired |
| Verticals (Resilience / FinOps / Change Safety) | pure decision modules | no cloud |
| Quality gate | `StaticVerifier` + `MatchTypeCrossCheckModel` + `InMemoryGroundingSource` | see [llm-strategy.md § T2](../architecture/llm-strategy.md#t2---reasoning-tier-quality-gate-required) |
| T1 similarity | `DeterministicEmbeddingModel` + `InMemoryPatternLibrary` | hash-based, no real embeddings |
Operator browser E2E tests use Playwright against the real Vite SPA with an explicit dev-test
profile. Route interception supplies a declared synthetic read-source manifest, incidents, agent
frames, and chat SSE response. These fixtures exist only inside the test runner and never activate
for `Console Web: Full Stack`. Backend integration tests separately exercise the same request and
bounded terminal turn-timing contract through the real Starlette route and evidence resolver.
Command Deck Run records prefer that server-authored turn timing for their processing span and use
browser transcript timestamps only when a terminal response has no valid turn-timing envelope.
Both isolated Playwright configurations discover only `*.spec.ts` files so colocated unit tests
cannot load an incompatible test runtime. The fixture runner starts Vite immediately and waits for
its `ready in` stdout marker instead of probing an unused loopback URL or dual-stack port. Each
process atomically leases one of ten slots: frontend ports `5274-5283` pair with live Operator API
ports `8020-8029`. Playwright workers inherit the parent's slot, exited-PID locks are reclaimed,
and traces, screenshots, and videos use a slot-scoped output directory. From the repository root,
`npm --prefix console run test:e2e:quick` runs the desktop slice, and the `console: Playwright quick
(desktop)` VS Code test task exposes the same path. The existing `npm --prefix console run
test:e2e` command remains the complete desktop and mobile matrix. Settings mock acceptance keeps
editor text areas at a readable 128-pixel minimum, retains 44-pixel touch targets, and walks all four IAM tabs with their reachable details.
The complementary `npm --prefix console run test:e2e:live` suite starts an isolated Operator Service
with production data adapters and test-only identity verification, without route interception. It
visits every registered Console panel, waits for the panel boundary to settle, rejects browser
exceptions, shared error states, and unexpected Operator API `4xx`/`5xx` responses, and verifies that
the tested route inventory remains synchronized with the production registry. Exact unavailable
contracts remain visible without being treated as runtime defects. The suite also submits a
deterministic current-time turn and an allowlisted Microsoft Learn web search through the live
Command Deck, then requires verified or grounded terminal evidence. A governed ontology-assurance artifact records the exact source revision, canonical run configuration and digest, workspace patch digest, authentication attestation, and exact request and projection ids; the runner rejects malformed source or workspace provenance before its first request. The authenticated external receipt accepts only the standard `http://localhost:5273` Console and `http://127.0.0.1:8010` Operator API origins, and its workspace patch digest includes non-ignored untracked files so an uncommitted file cannot disappear from the recorded provenance.
### Backed by dev-up.sh (still local)
| Subsystem | Local backend | Prod backend |
|-----------|---------------|--------------|
| Runtime state store and service integration | `pgvector/pgvector:pg16` on `:5432` | Azure PostgreSQL Flexible + pgvector |
| Destructive migration validation | Separate `pgvector/pgvector:pg16` cluster on `:5433` | Isolated CI validation database |
| Event bus (integration tests) | Redpanda v26.2.2 pinned by manifest digest on `:19092` with at least two partitions (Kafka wire) | Event Hubs Kafka on `:9093` with at least two partitions |
### Fixed workspace ports
Committed VS Code settings keep each local web surface on one predictable port. Manual Studio runs
on `5474` and starts with the authenticated Console full stack so the in-product help library is
available without a separate command.
The committed frontend launch passes `localhost` to Vite and opens the same
`http://localhost:5273` origin after readiness. It does not substitute `127.0.0.1` in the launch
command, so the browser, MSAL cache, and CORS contract retain one canonical origin.

| Surface | Default address | Workspace entry point |
|---------|-----------------|-----------------------|
| Design mocks | `http://127.0.0.1:5373` | `Design Mocks: Static Site` launch or `design mocks: serve (5373)` task |
| Console SPA | `http://localhost:5273` | `Console Web: Full Stack` (recommended) or `Console Web: Frontend` (SPA only) |
| Manual Studio | `http://127.0.0.1:5474` | `Console Web: Full Stack` or `console: start full stack` task |
| Operator API | `http://127.0.0.1:8010` | `Console Web: Operator API` |
| Document Ingestion API | `http://127.0.0.1:8011` | `Console Web: Document Ingestion API` |
| Document Processing Worker health | `http://127.0.0.1:8012` | `Console Web: Document Processing Worker` |
| Isolated Executor health | `http://127.0.0.1:8013` | `Console Web: Isolated Executor` |

The `design mocks: serve (5373)` task calls `start-design-mocks.sh` through the managed local-service
runner. Matching launch inputs and verified same-checkout ownership allow an existing server to
be reused; first-start output and `event=reused` both complete task readiness. An unmanaged port
owner or changed launch inputs return exit code `75` without stopping the existing process.
Stopping the managed owner stops its server before releasing the lock. Design mocks remain an
explicit loopback-only preview, separate from Console startup and deployed service authority.

The `Console Web: Full Stack` compound starts the five independently packaged backend services, the
Console SPA, and Manual Studio. The generic Console build loads `/fdai-config.js` before its module
entry and ships an exact null placeholder. Deployment tooling may replace that file only in a private prebuilt copy
with schema-validated public HTTPS and Entra bindings; unknown fields and a second tenant rewrite
fail closed. Local launches still import only service-owned distributions, and the local Isolated
Executor remains a durable shadow consumer without managed-resource identity. The compound doesn't
start static design mocks or fixture applications.

The task-backed `console: start full stack` supervisor additionally starts Manual Studio and the continuous inventory reconciliation and observation campaign modes from the Core distribution. Its managed preparation command defers authoritative inventory refresh to that reconciliation process, allowing the frontend and service processes to start while inventory collection runs. When preparation has completed but the compound does not attach the supervisor, the visible `console: start local services` task starts the same prepared service set without repeating preparation. Local readiness and the 10-minute watchdog include all three processes plus the active-scope inventory coverage fence, so a stopped help library, stopped inventory producer, or checkpoint that does not match the active generation and exact scope set keeps the stack unavailable. Newer pending observations lower answer completeness but do not make a continuously collecting process unready. The startup supervisor gives generation recovery and graph projection a bounded 180-second readiness window before it reports failure and stops its child processes. Standalone preparation keeps the synchronous authoritative inventory stage and reuses it only when that same checkpoint check passes; unchanged files cannot hide a stale database generation.

The process launcher sets `FDAI_EXECUTION_VENUE=local` independently from `RUNTIME_ENV`. Local
state uses Docker PostgreSQL on `127.0.0.1:5432` with the owning service role, and local event
transport uses Redpanda on `127.0.0.1:19092`. Console preparation checks a 2 GiB development
database bound by default. Exceeding `FDAI_LOCAL_DATABASE_RECREATE_MAX_BYTES` blocks preparation
with an actionable message and preserves the existing database and broker. An ordinary start
or restart never authorizes deletion. `dev-status.sh` reports the size, the largest tables, and
growth since the last report, warning at 75% of the bound. The storage report also separates heap,
indexes, TOAST, estimated dead rows, and index usage; `--details` measures binary payloads, expired
cache rows, and recorded retention policies without returning stored content.

`compact-local-database.py` applies the services' newest-N state retention to existing rows and
defaults to a dry run. Its optional byte budget blocks deletion when the required retained window
cannot fit. Cleanup commits bounded batches under one deadline and reports failures explicitly.
`--vacuum` runs ordinary vacuum through the table-owner role; the separate `--vacuum-full` option
explicitly requests a rewrite. It never touches evidence tables, the audit log, or the inventory
journal. See [database storage diagnostics](../../runbooks/database-storage-efficiency.md) for
measurement semantics, approval boundaries, and migration prerequisites.

Compaction connections have a five-second connection deadline, a 30-second statement deadline,
and a one-second lock deadline. `--vacuum` also sets the local `state_kv` and TOAST autovacuum
scale factors to 0.01 with a 1,000-row threshold, so obsolete row versions become reusable sooner.
These table-local settings do not change retention or authorize evidence deletion. A rewrite can
recover unused space, but subsequent writes can grow the database again.

The PostgreSQL state adapter reuses a stored JSONB body only when its PostgreSQL text
representation is identical to the incoming body. Every write still refreshes `updated_at`,
and numeric representations such as `1` and `1.0` remain distinct. This avoids repeated TOAST
copies without suppressing a write, changing retention, or discarding an observation. A bounded
PostgreSQL 16.14 sample comparison of `pglz`/`lz4` and three TOAST targets kept the current
compression defaults: none of the alternatives reduced total space across the three large tables.

Only an explicit `prepare-console-state.sh --allow-recreate` request permits discarding that
disposable local generation after services stop and backup/history requirements are reviewed.
The entire database and dedicated broker generation are then recreated before the canonical
legacy and service migrations. Preparation retains at most 200 Code Security repository
registrations in a private bounded file and restores them with fresh hash-chained audit entries
after all migrations succeed. That file is not a full database backup: Incidents, historical
audit, requests, claims, and other operational evidence do not survive an explicitly selected
reset. Without an independent backup, their disappearance is data loss, not successful recovery.

A conflict, malformed recovery file, partial migration, broker reset failure, or restore failure
blocks startup and retains the private recovery inputs. Redpanda defaults every local topic to
24-hour and 256 MiB per-partition retention; inactive consumer-group offsets use the same 24-hour
horizon with a one-minute cleanup check, while the startup probe topic remains stricter.
Preparation refuses remote, alternate-port, alternate-database, active-connection,
active-consumer, foreign-supervisor, and nonlocal Docker targets. Local readiness rejects measured
primary Core lag above 1,000 records. Explicit development generation reset never truncates one
audit or observation family independently; deployed evidence remains subject to verified archive,
restore, retention, hold, and purge policy.
The first `db-integration` shard follows the same local-only database boundary. Its job environment
declares both the root and service-owned DSNs against the loopback PostgreSQL service container.
After creating `fdai_services`, the preparation step publishes that DSN as the default
`FDAI_DATABASE_URL` for the remaining service migration and database tests. No later step depends
on an editor-inferred dynamic environment context.
Preparation keeps the semantic physical topic at the deployed Event Hubs floor of two partitions and sets `FDAI_OPERATING_MODEL_TOPIC=fdai.operating-model`. The same logical-topic filter and monotonic provider run locally and when deployed; an absent publisher leaves the mapping unavailable and never creates sample service identity.
A deployed Azure process sets `FDAI_EXECUTION_VENUE=deployed` and uses its service-owned Azure Database for PostgreSQL DSN and Event Hubs Kafka endpoint. Venue selection never changes evidence authority, promotion state, human identity, or executor authority. Every service-owned process startup path records exactly one versioned, content-addressed `RuntimeScopeReceipt` before startup, binding the stable service id, cloud-operations product purpose, selected venue, complete capability row, and the only permitted variance classes: credentials, endpoints, provider scope, and scale. A same-module `serve("module:factory")` delegation records that one receipt in the factory, so direct Uvicorn loading and service-owned CLI launch cannot omit or duplicate it. Both external-state and execution authority remain false; the receipt proves startup configuration, not provider reachability or operational success. The AST venue gate discovers every entry point and rejects direct, aliased, or computed raw venue reads outside the shared contract. Move schema parity through the legacy and five service-owned migrations, then regenerate target Settings, catalog, ontology, and inventory projections from their authoritative inputs. Never clone local `audit_log`, `state_kv`, approvals, idempotency records, leases, or executor receipts into a deployed environment; those records retain the source venue's causality and authority.

The second `db-integration` shard runs the provider-contract Docker matrix against only the
isolated validation PostgreSQL port `5433` and Redpanda host port `19092`; Compose clients use
`redpanda:29092`. The same assertion file runs the fake and real adapters, but real mode is an
explicit CI opt-in. It creates one exact temporary database and UUID-scoped topics and consumer
groups, then deletes only those resources. A loopback-only socket guard blocks cloud calls, and
missing Docker services fail the real shard instead of becoming a successful provider result.

The `database_host_binding` deployment mode changes only the deployed service's non-secret `POSTGRES_HOST` binding. Every service root requires a non-empty host, Core forwards its validated `llm` object to the child module, the sealed guard rejects other command or environment drift, and exact apply must repeat the plan's mode and digests. A Core model transition derives that `llm` object from the repository's resolved-model manifest and web-search policy instead of the secret service tfvars. The materializer requires the manifest's canonical digest to match the image attestation, accepts exactly one HTTPS endpoint origin, and leaves web search disabled unless the artifact has a matching candidate and the repository policy supplies an allowlist. When a legacy Core revision lacks the reviewed Event Bus topics, database host, and model bindings together, one Core-only transition seals all three modes and runs every dedicated guard over the same plan; any fourth environment change remains blocked. The independently deployed Operator renders and requires the typed incident request plus read-investigation completion topic and consumer group, so the topic guard validates their exact values. The isolated Executor migration similarly fixes its command, receipt, and DLQ transport values together with `FDAI_EXECUTION_VENUE=deployed`; an unrelated environment change remains blocked. Local composition continues to use its loopback host, so the transition does not change execution venue or reuse a deployed DSN locally. Database venue also doesn't change metering authority: Core appends `llm_invocation` with table `SELECT, INSERT` and `USAGE, SELECT` on `llm_invocation_invocation_id_seq`, while Operator reads the table with `SELECT`. The grant migrations revoke `PUBLIC` access, neither role receives table update or delete privileges, and Core receives no sequence `UPDATE` privilege. Both venues also recover incident lifecycle history through the same concurrently built partial `audit_log.action_kind` index instead of scanning JSON payloads.

Opening a workspace doesn't start the Console topology; run `console: start full stack` explicitly from the trusted primary checkout so setup never competes with editor initialization. The task verifies shared-Git ownership, runs `prepare-console-full-stack.sh --defer-authoritative-inventory`, then runs `start-console-services.sh`. Preparation first validates all service-migration branches and write ownership. It then restores runtime PostgreSQL on port `5432`, the isolated validation PostgreSQL cluster on port `5433`, Redpanda, and ClamAV before it evaluates seven synchronous stage fingerprints: Console dependencies, local migrations, runtime environment, Settings projections, catalog projections, service environments, and Entra redirects. It records authoritative inventory as deferred to the managed reconciliation process. That process promotes inventory snapshots and, because the local launcher sets `FDAI_INVENTORY_OPERATOR_GRAPH_PROJECTION=1`, rewrites the Console inventory graph projection from the active snapshot whenever its snapshot or freshness changes, so the Architecture view works without the synchronous refresh. Standalone preparation without the defer option evaluates all eight stages synchronously. Tracked-source fingerprints derive from Git index identities and current worktree differences, include non-ignored additions plus the exact contents of explicitly named private files, and exclude ignored generated directories. Preparation and service launch emit content-free `duration_ms` events for each input digest and preparation stage. A stage is reused from its exact inputs and required outputs without requiring an already-running application stack. Reuse also requires the expected authentication mode, managed ownership, and current readiness, and a changed fingerprint never bypasses the managed whole-stack restart boundary. Database-backed stages also include the local PostgreSQL volume identity, so recreated volumes cannot inherit stale file markers. The stages that materialize projection rows also bind each database's current OID, recorded after local-state preparation, because size-bounded maintenance drops and recreates the database inside the retained volume; the Settings and catalog projections then run again instead of reusing markers for rows that no longer exist. A missing or changed dependency stage runs frozen `uv sync` for every Python workspace package and lockfile-backed `npm ci`; it also requires the independently packaged worker and Executor entry points before the stage can be reused. Dependency repair finishes before the supervisor starts any service process, so package reconciliation cannot become an implicit application launch. Each external command runs through `run-bounded-command.py`, which streams output and latches either its total or no-progress deadline once. The runner keeps signaling the complete child process group even when its direct child exits first, sends `SIGTERM` at expiration, and escalates to `SIGKILL` after the declared grace period. `--force` invalidates every synchronous stage.

The supervisor launches each allowlisted `run-console-service.sh` in parallel with its own lock, fingerprint, log, and lifecycle. It emits `started` after all launchers are spawned, but the VS Code task remains active until the supervisor emits exactly one terminal `ready` or `failed` event. The complete readiness gate defaults to 60 seconds and has a 65-second outer process-group deadline. Every child exit, readiness failure, signal, or managed-lock failure before readiness emits `failed` and returns nonzero. Duplicate explicit starts run concurrently through the managed lock and fingerprint reuse path instead of being silently ignored. The active supervisor preserves one retry-stable local analyzer run identity: a duplicate start reuses it, while a new supervisor generation creates a fresh identity whose readiness still requires the first clean tick. After shared readiness passes, the duplicate start exits successfully and only the generation owner continues supervising long-lived children. The schema-valid `silent` overflow policy applies only after the two-instance ceiling is reached and never opens an interactive prompt. `console: wait full stack ready` is a separate ten-second diagnostic after a successful start, not a second startup phase. Its text mode emits the wait budget before polling; JSON mode remains one machine-readable document. The Core launcher rejects modified or untracked active prompt files so local answers cannot silently use a different prompt than the checked-in revision. A deliberate prompt-development run can opt in with `FDAI_LOCAL_ALLOW_DIRTY_PROMPTS=1`; standard startup remains closed. The Core and Operator recovery tasks apply the same named-service readiness check and emit terminal markers instead of treating process spawn as readiness. Changed or foreign ownership replaces only the managed task or fails. Launchers that wait for readiness install `INT` and `TERM` forwarding before they spawn the managed runner. Shutdown signals stop and reap both the readiness probe and the runner, allowing `run-local-service.sh` to close its detached child process group instead of leaving analyzer or Cost Analytics loops behind.

The local analyzer launcher explicitly forwards the service-owned `FDAI_STATE_STORE_DSN` alongside
its inventory DSN. This binds the same read-only decision-evidence admission provider used by the
target selector; omitting it holds state-bearing candidates as `unverified_state_fact`. The binding
does not promote an ActionType, raise autonomy, create a finding, or grant execution authority.
Standalone ordered preparation refreshes read-only Azure Resource Graph inventory and materializes sanitized model, runtime Settings, Rule, and Ontology projections only when their stage inputs change. Managed full-stack preparation defers only the inventory refresh to the continuous reconciliation process. These declarations do not create findings, observed inventory, readiness, or execution authority. An unavailable or unauthorized provider leaves inventory explicitly unavailable instead of substituting fixture data. Full-stack startup requires a trusted workspace and committed policy without weakening authority.
Loopback ownership checks use bounded 250 ms IPv4 and IPv6 socket probes and do not retain the
service lock while connecting. Shutdown allows ten seconds before stopping the child group; the
Operator ends its open Console streams on the signal, so an open browser no longer exhausts that
grace;
local-state cache reuse also verifies the live legacy and all five service migration heads, so same-volume database recreation reruns schema preparation instead of trusting a stale file marker. Wrapper loss signals its leader. Run `console: prepare full stack` before an individual service or
debug launch.
The ignored local runtime environment records the validation cluster as
`FDAI_VALIDATION_DATABASE_URL`; the detached validation queue maps only that value to
`FDAI_DATABASE_URL` for selected integration tests. It never supplies the active runtime DSN.
A separate cluster is required because Alembic role changes are cluster-global.
The same migration creates the principal-scoped `conversation_image` repository in local and
deployed PostgreSQL. Command Deck history therefore restores sent images through the same
authenticated Operator API route in both profiles; neither profile stores inline base64 in turn
metadata or browser transcript caches.
The compound completes `console: prepare full stack` before starting its children, so only stale
migration, backend-environment, non-inventory projection, or Entra stages run synchronously. The
managed inventory process starts with the children and remains part of complete readiness. The Core runtime and
its managed local jobs connect through `SET ROLE fdai_core`, reuse one bounded async StateStore pool, and close it during ordered shutdown. The Operator
environment derives its JWT audience from the browser API scope, requires matching browser and
Azure tenants, disables raw-group fallback with unmatchable local slots, and connects through
`SET ROLE fdai_operator`. Run the preparation task first for a standalone Core Runtime or Operator
API debug launch.
The preparation sequence registers `http://localhost:5273` as the canonical Entra SPA redirect and keeps `http://127.0.0.1:5273` as a compatibility redirect.
The launcher always opens the canonical origin because browser OAuth cache, conversation history, response preferences, and screen context are origin-isolated; the frontend still listens only on IPv4 loopback. A remote VS Code integrated browser may rewrite the forwarded origin to `127.0.0.1`, so canonical authentication evidence uses `http://localhost:5273` in a regular host browser.
The helper preserves redirects, permits loopback HTTP only, and stops when the active tenant or registration permission is wrong. Local transport always uses loopback Redpanda. Deployed Event Hubs credentials and refresh behavior remain owned by the deployed runtime profile.
When a resolved-model artifact is present, the same preparation step validates its narrator
endpoint as an HTTPS origin and writes `FDAI_LLM_ENDPOINT` with `LLM_RESOLVED_MODELS_PATH` into the
private local runtime environment. A missing or malformed narrator endpoint stops preparation
before Azure provider access instead of allowing the core runtime to fail after launch.
An optional local configuration-baseline conversation binds three ignored artifacts through `FDAI_CONFIGURATION_BASELINE_JSON`, `FDAI_CONFIGURATION_BASELINE_DOCX`, and `FDAI_CONFIGURATION_OBSERVATION_JSON`. Supply all three to the Operator API launch after the full-stack preparation step. Avoid editing the generated `.fdai/local-runtime.env` because preparation replaces that file.
Partial configuration, a baseline integrity mismatch, or a DOCX digest mismatch stops Operator API startup; callers cannot replace the pinned scope, version, digest, or document. When the binding succeeds, local composition registers the same context for deterministic chat and the GET-only Configuration baselines panel.
The panel runs the configured observation source per request, reports an absent binding as unavailable, never substitutes fixtures or cached Azure state, and binds campaign state to PostgreSQL when available.
Campaign revisions and audit receipts survive restart; without persistence, review is not configured and no in-memory fallback is used. Local composition registers the pinned artifact as the only active immutable registry entry, so history cannot invent unconfigured versions.
Deployment requires absolute mounted baseline JSON and DOCX paths plus `FDAI_CONFIGURATION_BASELINE_RESOURCE_GROUP` in the reader allowlist, reusing that reader's Managed Identity and bounded HTTP client.
Missing identity, scope escape, malformed files, or integrity mismatch blocks startup; success adds only read evidence, durable campaign/report state, and independently reviewed shadow scheduling.
While startup probes run, the browser keeps the initial skeleton and retries only fetch-level `GET /iam/self` failures for about 28 seconds.
An HTTP response, authentication failure, malformed payload, or exhausted schedule stops at the existing access-recovery surface.
After IAM bootstrap succeeds, Dashboard treats `GET /kpi` as its required backbone and leaves the
route skeleton as soon as that response resolves. Optional FinOps, promotion-gate, and autonomy
projections join independently; `404`, `501`, or `503` renders them unavailable and never fails the complete Dashboard.
Every browser Operator API request also has a configurable 30-second default timeout. A stalled fetch
is aborted and enters the existing route error surface instead of leaving a permanent skeleton. Local and deployed Browser evidence use the same Reader-only v2 workspace route and PostgreSQL views, retain v1 for deployment skew, label cursor pages as drift-aware, separate admitted metadata from non-identifying withheld counts, and render a missing v2 route unavailable; neither venue substitutes fixtures or treats the v1 envelope as v2 evidence.
Each long-running Console task permits one VS Code instance. The core task and debug launch also
share `.fdai/core-runtime.lock`; a second process fails before joining Kafka consumer groups. This
prevents task/debug overlap from creating duplicate Pantheon consumers and continuous rebalancing.
The core runtime, Operator API, and frontend tasks use separate dedicated terminal groups and clear only
their own previous output when restarted. Operator API startup stays silent and never takes editor focus.
VS Code marks each background task ready only after the
Pantheon bridge starts, Uvicorn completes application startup, or Vite publishes its local address,
respectively, so a spawned process isn't presented as a ready service.
The standard local Azure profile uses the same lock by default when `FDAI_RUNTIME_LOCK_FILE` is unset, so a direct `python -m fdai` launch cannot bypass the singleton guard. Production runtimes continue to use a process lock only when the deployment configures one explicitly.
The core runtime remains the only Pantheon owner, and local and deployed interactive reads use the same execution-mode policy and fail startup when intent IDs, Heimdall ownership, or plan bindings drift. Embedded direct Pantheon chat delegation is fixture-only. The Operator API uses bounded logical topics on `fdai.pantheon.objects` for Bragi and drains confirmed action drafts through its durable `ActionConfirmationBridge` to the configured Core event topic.
A startup probe confirms response and action workers before traffic is accepted. The client reuses a joining consumer across retries and allows a 20-second initial Event Hubs group join.
`GET /chat/health` reads semantic bridge worker readiness directly and does not require a durable
`conversation/chat.health` projection row. It returns HTTP 200 with `starting` or `event-bridge`
mode so a missing unrelated projection cannot be reported as an unreachable model. Semantic and local narrator fallback streams use the same authoritative `ConversationAssuranceReader`.
Production replicas share the server consumer group so one replica answers each request. The singleton local core uses a process-scoped server group so a restart begins at the current physical-topic offset instead of replaying unrelated Pantheon traffic from a previous process.
Requests carry salted SHA-256 user and session references rather than raw identities; timeouts or invalid responses become an explicit agent-to-Bragi handoff instead of a fabricated specialist answer. The same latency profile selects the same direct, streamed, or detached mode; only measured provider latency and configured evidence availability can change it.
The explicit local Azure CLI principal alternative bootstraps through `GET /local-auth/me`. Standard full-stack preparation always selects Browser Entra despite stale private Vite values. CLI-principal debugging requires `--auth-mode azure-cli` plus paired browser and API confirmation. The standard VS Code compound pins its browser and debugger-owned API to local Entra, while task launchers pass one immutable expected mode to every child. Only the separately named `console: start full stack (Azure CLI debug, Contributor)` task passes Azure CLI mode; `tools.console` sets the same paired API confirmation. Live E2E clears both flag pairs, and the fixed `Contributor` mode cannot validate `Approver` or `Owner` approval access.
The Operator Service resolves the active interactive CLI user at startup, applies a fixed
Contributor ceiling, and returns a browser-safe profile plus a process-local session nonce. It
accepts that nonce only from loopback clients, and browser requests also need an exact configured
origin. Production composition delegates channel verification, durable HIL delivery, and IAM database assembly to `iam_composition.py`, while the local identity factory stays in the existing authentication module. This keeps the composition root below its reviewed fanout ceiling. The Azure Resource Manager token remains inside the API process. Direct Psycopg stores
normalize the SQLAlchemy driver marker before connecting. Retention workers receive column-level
`UPDATE` only on the immutable lock keys required by `FOR UPDATE SKIP LOCKED`; table-wide `UPDATE`
remains unavailable.
The long-running core and Operator API tasks preserve their terminal output in
`.fdai/logs/core-runtime.log` and `.fdai/logs/operator-api.log`. Every captured child-output line begins
with a Python logging-style timestamp containing milliseconds and the local timezone abbreviation,
for example `2026-07-28 15:25:53,717 KST`. Each log also records service start and stop timestamps
plus the child exit code and uses private local permissions. Logs rotate at 1 MiB with up to three
previous generations retained. A bounded terminal queue prevents a stalled VS Code terminal from
blocking complete file capture; oversized entries are truncated at the configured file ceiling and
carry an explicit marker. The full-stack supervisor does not relay each child's high-volume stdout
into a second aggregate log; its lifecycle/readiness messages and startup errors remain visible,
while service diagnostics stay in their owned rotating files. Individually started service tasks
still expose their terminal stream. These gitignored diagnostics survive a task terminal closing; they
don't replace the structured `warnings.jsonl` warning and error record. The core terminal keeps its
machine-readable JSON stream, while the core file renders those records as `LEVEL: logger: message`
lines to match the Operator API log. The local Operator API uses the same structured logger and honors
`FDAI_LOG_LEVEL` with an `INFO` default. Its Uvicorn access log is disabled, and `aiokafka`, `httpx`,
and `weasyprint` records below `WARNING` are suppressed while FDAI lifecycle and decision records
remain at `INFO`. The Event Hubs adapter also suppresses aiokafka's context-free per-socket
authentication success messages and emits one `event_bus_consumer_started` record per logical
consumer with its topic, consumer group, client id, and authentication mechanism. Dependency
warnings and errors remain visible. Identical warning-or-higher aiokafka failures retain the first
record and a periodic `suppressed_count` summary, while different rendered failures remain separate.
The shared local warning file retains at most 4 MiB from the latest 24 hours. Every append enforces
the byte cap under the cross-process lock; pressure retains the newest half-window and a
`log_retention_truncated` marker, without unbounded backup generations or full-file rewriting on
ordinary writes. Startup reclaims an oversized existing file even after recent shared cleanup;
a shared five-minute cadence enforces age retention. Structured records are bounded at 64 KiB.
These diagnostics can evict older entries before 24 hours and are not a complete audit history.
Their retention never deletes authoritative Events, Incidents, audit rows or activity projections.
Short-lived readiness consumers cancel and drain fetch I/O
before closing their group coordinator and socket, so an intentional probe shutdown isn't reported
as a transport failure. Startup model latency probes use a bounded Azure Responses API
output-token budget supported by every configured reasoning candidate. Core readiness samples use
stable `startup-readiness:<probe-id>` correlation ids, and Operator API latency samples use stable
`operator-api:*:latency-probe` correlation ids, so measured probe usage isn't filed as uncorrelated
traffic.
An unavailable operational-alert channel is logged at `INFO` only for the explicit local execution
venue and at `WARNING` otherwise; the shared execution-venue resolver is authoritative. Each
observation campaign run closes its activity and snapshot stores before exit, including failure.
In both local and deployed consoles, an agent-card Ask action allocates a fresh user-scoped
conversation key while persisting the selected agent in the conversation summary before submit.
The browser never uses a stable per-agent key to resume an earlier transcript implicitly.
Core, Operator API, debugger, and local tasks place the owning service and shared contract SDK
source directories first on the Python import path. Another worktree's editable-install metadata
therefore can't launch stale source or cross the independent-service implementation boundary.

### Workspace context hygiene

VS Code excludes dependencies, caches, generated reports, local state, secrets, Terraform state, scratch output,
and `.improve/` from Explorer, search, and file watching. This reduces editor load, keeps local artifacts out of workspace search,
and prevents duplicate Problems entries from worktree copies. These discovery preferences don't change evidence, identity, authority,
or runtime adapters; source, tests, and owning design docs remain searchable, and Terraform indexing preserves tracked `.tf` directories.

The workspace also disables `terminal.integrated.showExitAlert`. A nonzero process exit remains visible in terminal output and task status, but VS Code doesn't raise a second toast after an interacted shell closes. This setting doesn't change shell integration, exit codes, task execution, or background-service readiness.

Pylance analysis covers the five service source roots, shared packages, independently packaged SDK
and benchmark sources, and repository maintenance scripts. Background workspace indexing is
disabled; open files still receive IntelliSense and diagnostics, and focused tests remain available
through the test runner. Pylance does not follow symlinked folders and records warning-level
language-server messages. Disabled library-source type inference bounds analysis work without
`light` mode. A profile-local Node.js heap ceiling is not claimed: Remote WSL machine settings are
shared by the server instance and a clean process-command check did not contain the attempted heap
argument. Configured workspace analysis, open-file diagnostics,
IntelliSense, and navigation therefore remain available. The validation worktree and linked local
artifacts cannot duplicate the workspace analysis set or add information-level log churn. The Chat context-usage
indicator remains enabled so a developer can move long work to the recorded session handover before the prompt reaches its limit. Copilot compacts agent conversation history at 80% of the selected model's context window, preserving automatic limit protection without a fixed early threshold. Next edit suggestions remain disabled; Chat, inline completions, context usage, and session records remain available.

The workspace loads the canonical `.github/copilot-instructions.md` entry point and the repository
`.github/hooks` directory. Nested `AGENTS.md` discovery and user-level Claude or Copilot hook
directories remain disabled for FDAI, so the same instruction or tool hook cannot enter one request
through multiple discovery paths. The dedicated `git: auto-pull` task, or the systemd user timer that
`make auto-pull-install` creates, owns background remote sync;
VS Code built-in autofetch remains disabled in this workspace.

The workspace treats `.github/workflows/deploy-dev.yml` and local composite action metadata as plain YAML and applies the GitHub Action JSON schema to local `action.yml` and `action.yaml` files.
Editor completion and structural validation remain available without extension diagnostics; remote tag checks, repository workflow contracts, and GitHub Actions runtime remain authoritative.

Workspace settings contain only resource-scoped Pylance controls. Machine-scoped Node.js settings
are absent because the shared Remote WSL server cannot isolate them by profile. The profile keeps HashiCorp Terraform as the single language server, and workstation
cleanup does not reduce it. Unused extensions outside the profile may be uninstalled locally.
The WSL bootstrap applies path-free machine settings that Profile sync cannot carry. These
editor settings never select identity, evidence, runtime, promotion, or execution authority.

The optional `dev-access: configure VPN on folder open` task activates only when the workstation
has local state for the isolated P2S development-access stack. A connected VPN causes the task to
restore the transient WSL Resolver binding without changing FDAI runtime resources. A disconnected
VPN opens Azure VPN Client once. The task then probes the mirrored WSL route eight times over a
bounded seven-second grace window, which absorbs route propagation after WSL or VPN restart. A
direct route applies DNS and completes successfully; a route that remains indirect reports the
Problems-panel error, and the developer still completes Entra sign-in and MFA. Workstations without
local dev-access state receive no prompt or network change.

### Console data in local development

The [Console Read Boundary](console-read-boundary.md) owns data sources, authentication, workload
evidence, and inventory queries. Live WARA parity renders exact scopes with ARG-supported `in~`;
this document retains the remaining local and deployed runtime bindings below.

Runtime policies use the same StateStore record in deployment and when local PostgreSQL is configured. Without durable local state, the
source manifest reports the settings store as unavailable or non-durable instead of claiming persistence. Readers see the sanitized
environment, durable override, and effective value projection. Owners can update only the allowlist through optimistic revision and atomic
audit checks. IRP changes apply to the next eligible alert; analyzer, inventory, and retention cadence changes apply to the next Job or
tick. Logging level and case retention/deletion day changes are labeled restart required and are loaded when the headless runtime starts. No
setting grants the local Operator API an executor identity or changes ActionType and Workflow promotion state.

Incident auto-open enablement, minimum severity, repeat threshold, and repeat window are also
startup-bound. The headless runtime loads durable effective values. An embedded local Pantheon uses
the same validated environment, defaults, and accepted-versus-held handoff outcome instead of a
separate fixed severity or window.

Detection coverage uses the same boundary. Both venues read analyzer runs, retained findings, and optional Kubernetes evidence from PostgreSQL; local exposes the same coverage route and readiness alias only when that store is bound. The managed local loop reuses the deployed one-shot CLI, logical Resource identities, fixed-rate cadence, publication ledger, and shadow posture. Provider identity is metric-query scope only, and missing or conflicting identity stops the tick. Both venues separate the five-minute analysis window from one-minute publication identity and suppress retries only after broker acknowledgement. Readiness requires the current loop and its first clean tick; transient source failures retry unready, while configuration and programming errors terminate.

The standard full-stack launch keeps narrator endpoint reconciliation enabled. Its independent
Operator Service binds a local-only narrator adapter only for `RUNTIME_ENV=dev`, reads
`LLM_RESOLVED_MODELS_PATH`, and uses a short-lived Azure CLI token without importing Core or
receiving executor authority. Health redacts endpoints, and model-only answers remain unverified.
The startup hook may allowlist the current public IP when permitted. Automated tests set
`FDAI_NARRATOR_AUTO_OPEN_AOAI=0`, and an unconfigured, unauthorized, or unreachable model safely
falls back to the deterministic answerer for that turn.
Full-stack preparation emits `LLM_MODE=azure` and `LLM_RESOLVED_MODELS_PATH` from an explicit override, then a validated `.fdai/resolved-models-vision.json`, then repository-local `resolved-models.json`, and binds metering to the read-model PostgreSQL instance. A vision artifact is eligible only when it also satisfies the core composition floor: a bindable T1 embedding plus either a bindable primary/secondary T2 pair or explicit top-level `hil-only` mode. An incompatible vision artifact falls back to the canonical artifact instead of stopping Core Runtime after preparation reported success. The LLM Cost panel and `query_llm_usage` chat capability share that measured reader in local and deployed profiles. Cost uses only
explicit deployment-to-family bindings; missing families stay unpriced. Conversation Assurance uses
the same local PostgreSQL conversation and assessment stores as deployment and always runs
deterministic terminal checks. Semantic review activates only with two distinct resolved model
families; a narrator-only or `hil-only` secondary stays inconclusive instead of using one model.
When the default artifact is missing, full-stack preparation generates it from existing deployments in the selected subscription and resource group. Discovery has a 120-second deadline and limits of eight accounts and 100 deployments per account. Exactly one account must supply a registry-matched narrator and embedding; ambiguity or discovery failure stops preparation. The atomic, gitignored file is owner-only and binds actual deployment names. Explicit selections and existing artifacts are never overwritten. Bootstrap binds only T1 and an observed primary reasoner, retains `hil-only`, and creates no resources, grants, or inference calls. Active model inference remains separately verified.
The committed VS Code tasks operate a Pantheon campaign only after an explicit operator command.
The supervisor task passes the standard loopback Operator URL and owner-only token-file path, never
the bearer value. Local Core binds the same PostgreSQL and Operator transport and starts no campaign
during process startup. Deployment may vary those bindings without changing assessment behavior.
When PostgreSQL StateStore is configured, both profiles persist ontology-owned failed-answer
attributions as idempotent hold-first adequacy reviews with a shadow audit record. Interactive local
without durable state leaves the optional review sink unavailable. Neither profile performs replay,
creates a proposal, or promotes a review from this intake path.

When `FDAI_MONITOR_WORKSPACE_ID` is configured, explicit Command Deck `query_log` commands use
the same bounded Azure Monitor Logs provider in both profiles. Interactive local obtains its data
plane token from the current Azure CLI context; deployment uses the dedicated Operator API managed
identity selected by `FDAI_MI_CLIENT_ID`. The workspace is server-configured and cannot be changed
by the browser. If the workspace, identity, permission, or telemetry is unavailable, the query
holds as unavailable without a fixture or model fallback. Deployed runtime-call evidence uses that provider only under an explicit deployed inventory flag: Operator records broker acceptance, Core records consumer admission, Azure Monitor binds both exact replicas, and the inventory writer joins only the matching no-authority pair. Repository Variable `ENABLE_RUNTIME_CALL_EVIDENCE` preserves that Inventory Job flag independently of the legacy Operator module, and platform `plan-runtime-*` or `apply-runtime-*` requests target only that Job while rejecting dependency drift outside it. Service plans use their separate transition to add or remove both exact Resource ID bindings; headless and local profiles keep `runtime_call_graph` unavailable. Both service roots require two distinct canonical, unpadded Container App ARM IDs. When migrated platform output is absent, Core reads the exact Operator name from independent peer state into a mode-0600 transient file, resolves both IDs through Azure, and removes the file without adding the name to the sanitized manifest.
Local preparation lists Log Analytics workspaces only inside the selected resource group and accepts a customer GUID only when exactly one workspace exists. Zero workspaces leave the provider unavailable, and multiple workspaces stop preparation instead of choosing one implicitly. Regeneration removes any stale local workspace id.
Remote Kubernetes lifecycle collection is an explicit local live-data opt-in; preparation removes inherited `FDAI_KUBERNETES_*` bindings by default.
Set `FDAI_LOCAL_KUBERNETES_LIFECYCLE=1` only with complete legacy values in `console/.env.local` or an owner-only fleet JSON file, defaulting to `.fdai/local-kubernetes-bindings.json`; an absolute `FDAI_LOCAL_KUBERNETES_BINDINGS_PATH` selects another private file.
The cache binds the selected path and bytes, while partial, group-readable, malformed, relative, or mixed inputs stop before provider access.
The file carries endpoint, CA, identity, and token-path metadata but no token value; local collection neither discovers clusters nor implicitly replaces the read identity, and disabled collection never probes a stopped cluster.
The local runtime environment generator supplies the active Azure CLI subscription and explicitly selected resource group to the bounded Azure read-investigation adapter. It discovers development operations gateway candidates only inside that scope and binds the URL only when exactly one candidate resolves. It derives the audience from the validated private `VITE_MSAL_API_SCOPE`, which is the same Operator API audience used by deployment. No candidate disables the wrapper, multiple candidates stop preparation, and a configured gateway failure reports unavailable without a direct-ARM fallback. The gateway uses separate reader and executor managed identities and does not give the local read
API an execution identity. Upstream deployment Terraform enables the development-only mutation operations for
the configured executor principal and passes the gateway URL and audience only to the headless core
Container App. That runtime binds `AzureGatewayDirectApiExecutor`; the Operator API keeps its read-only
gateway transport and never receives enforce capability. The executor must first request a server-issued dry-run receipt
for the exact registered operation, arguments, and idempotency, audit, stop-condition, rollback,
and impact evidence. The gateway confirms the target through a bounded reader-identity ARM GET,
stores the receipt in private Blob storage for five minutes, and consumes it once with ETag
compare-and-swap before taking the target-scoped resource lease and calling ARM. Caller-asserted,
changed, expired, or replayed receipts fail before mutation. An ARM
long-running operation remains `submitted`; only the executor can resolve its server-owned status
URL through the original idempotency key. A stale pending claim is recovered with ETag
compare-and-swap after its bounded timeout instead of remaining blocked indefinitely.
Local preparation also creates mode-0600 local-only operator-request receipt signing seeds for Core
and Operator when deployment Key Vault bindings are absent. The generated values stay under
`.fdai/`, are not copied into docs or manifests, and mirror the deployed producer split without
granting either service the other's signing identity.
Repeated identical plans return the same unconsumed receipt. A consumed or expired plan needs a
new idempotency key. ARM throttling honors a bounded `Retry-After` for at most three attempts, while
mutation `5xx` responses remain ambiguous and aren't automatically repeated.

The same read-investigation wiring constructs the bounded Azure subscription-health provider. It defaults to a resource-group allowlist; interactive local selects server-owned `subscription` mode with a 1,000-resource cap because its authoritative inventory already reads the complete subscription, while deployment retains `resource_groups` unless deliberately bound with an appropriately scoped reader identity.
Browser and model input cannot change the mode. The local factory injects the provider only when read-investigation wiring is present,
preserving the read-only data-plane boundary.

Direct Command Deck reads also use the same owner-scoped run-ledger executor in both profiles.
Interactive local binds it to the configured local PostgreSQL database; deployment binds it to
Azure PostgreSQL. Both persist the canonical request digest, lease, usage, and terminal result so a
completed retry replays without another provider call. Browser input cannot select the ledger
owner, widen the Azure scope, or replace the server-owned reader credential.

Both profiles share the bounded PostgreSQL type map and `InventoryQuery` verifier. Interactive local
reads current state from the Azure CLI graph and scoped Activity Log through its reader token;
deployment uses promoted PostgreSQL inventory and its dedicated reader managed identity. Both fix
subscription and resource-group scope at composition, re-resolve follow-up selectors, and apply the
same 30-day Activity Log rules. Browser or model input cannot widen scope, and missing or mismatched
history evidence remains unavailable instead of falling back to snapshot inference.

The local factory starts all 15 agents by default. `FDAI_START_PANTHEON` is a disable-only control:
unset means enabled, while `0`, `false`, `no`, or `off` disables the runtime. When Event Hubs is
configured, the agents use that Azure transport under a dedicated local consumer group. Otherwise,
the local in-process EventBus carries real Pantheon messages and exposes the agent SSE snapshot. It
does not create Azure evidence, durable state, or execution authority. If Kafka rejects a configured
topic during startup, the Event Hubs adapter closes the failed consumer before surfacing the error.

Forecast learning uses the same PostgreSQL episode store and Heimdall handlers in both profiles.
It activates only when `FDAI_FORECAST_TARGETS_JSON` is configured. Deployment supplies raw ticks
through the opt-in Container Apps Job; local development can invoke the same mechanical tick CLI
without creating synthetic metrics or giving the console a write path.

The local runtime environment generator writes the canonical logical and physical topic names for loopback Redpanda without reading deployment state. It verifies the selected resource group in the active Azure CLI subscription before creating the environment. Both profiles execute the same explicitly typed semantic JSONB claim and projection statements. It also
derives a non-identifying consumer instance hash from the local user and host so concurrent developers never join the same Event Hubs Kafka
consumer group. Automation can set `FDAI_LOCAL_CONSUMER_INSTANCE` to a lowercase alphanumeric-and-hyphen identifier of at most 20 characters
when it needs a stable explicit name. Generated core, Pantheon, and Operator request groups use that instance, while deployed Operator
request groups use their runtime hostname. Live and Agent observation use different process-local replay rules. The Live stage hub retains at most 256 accepted frames for 60 seconds and replays them in observed order to a new subscriber. The Agent hub retains one latest
validated `agent.state` event per agent and seeds those values while registering each new subscriber under the same lock. These bounded
process-local snapshots hydrate a refresh without polling, but they are not durable history replay and disappear when the Operator process
restarts. `FDAI_LIVE_STAGE_CONSUMER_GROUP_ID` must still be distinct for every independently
running Operator process or replica so each hub consumes the complete `fdai.pipeline.stages` stream. Its default preserves single-process
compatibility only. The isolated E2E launcher always replaces an inherited value with a UUID-scoped group and never joins the group used by
the browser-serving Operator.

Workflow definitions use the deployment enforce allowlist; ActionTypes retain promotion and risk gates.
Enforce requires Azure event transport and a durable database shared with workflow approval evidence.
Both expose body-free resume, safe cancel, and bounded effect-free retry over durable Process state.
They repeat App Role and allowlist checks, share the attempt cap, and reject unsafe retry or cancel.
Thor never receives the developer credential; execution stays in the deployed Managed Identity runtime.
Scenario replay, recording executors, VM-task fakes, synthetic data, and scope fixtures stay pytest-only.
The explicit pytest fixture builder binds a synthetic inventory graph and registers no Azure
inventory warmup or shutdown lifecycle; interactive local composition always keeps the live Azure provider.

When FDAI's Azure PostgreSQL, Event Hubs, runtime, or executor resources are absent, the associated surfaces are unavailable or empty with
no runtime claim. Repository catalogs and schemas remain visible because they are configuration-as-code, not observed runtime evidence.
Local and deployed Operator API factories load the same validated Best Practice definitions for the Rules `Controls` reference view. This
parity does not create a runtime claim: without an authoritative evidence provider, both factories expose every control and requirement as
`Unknown` with source `not_connected`. Both factories also register the read-only catalog query function in the same ontology release, so
local and deployed Command Deck turns share its typed, bounded, non-mutating evidence contract.

The local API exposes `GET /system/data-sources`; in the standard full stack, its production PostgreSQL read-model adapter points to local pgvector.
Before accepting traffic, the local Operator API runs a bounded `SELECT 1`; failure stops startup, while success lets PostgreSQL entries report `available` and `reachable=true`.
Configured remote and Azure request-time sources remain `unknown` until their own evidence contract verifies them.
`FDAI_DATABASE_URL` and `FDAI_AUTHORITATIVE_OPERATOR_API_BASE_URL` select mutually exclusive profiles, and configuring both stops startup before either provider is constructed.
The manifest therefore cannot describe local PostgreSQL while allowlisted requests are served by the remote API.
Remote forwarding matches only decoded canonical allowlisted paths; normalized, encoded, duplicated-separator, and control-character variants remain local.
It discards upstream cache directives and emits `Cache-Control: no-store`, so authenticated operational evidence never enters a browser or shared cache.
A remote failure before response headers becomes bounded JSON `503`; a later failure closes the body without a second ASGI response start.
In either venue, the manifest declares `/provision/stream` as authoritative durable replay only with the Operator PostgreSQL store configured.
Without that store, the registered route is explicitly unavailable, so the Console neither issues a blind stream request nor substitutes Sample state.

Runtime skill inspection follows the same rule. Production reconstructs the enabled catalog from
signed PostgreSQL trusted-artifact records before accepting traffic. Interactive local exposes the
same Reader-gated `/skills` contract and narrator verbs with an empty fail-closed snapshot unless a
durable verified store is explicitly composed; it never invents installed skills or load outcomes.

Agent Activity keeps live runtime frames separate from durable source projections. Local and deployed profiles both load `GET
/agents/activity` before applying `/agents/stream`, and neither copies scan or read history into the action audit chain. Selecting an
observed agent still shows its live state, current work, runtime binding, state timestamp, stream provenance, and incident context without
inferring an audit event. The headless Pantheon publishes health-derived `agent.runtime-state` frames on the same `fdai.pipeline.stages`
transport that carries control-loop progress. The Operator API distinguishes runtime-state frames from stage frames and forwards only agents
whose consumers are live and whose health probe isn't in error. Interactive local and deployment use this same cross-process path; the local
profile changes the PostgreSQL binding, not agent activation or stream semantics. The browser also retains the newest 100 observed SSE
frames for the lifetime of the tab and renders them as a separate live journal. Runtime heartbeats prove connectivity but don't count as
work; collecting, analyzing, deciding, executing, approving, auditing, Incident, and handoff frames do. This journal is bounded and
non-durable, resets on reload, preserves each frame's recorded source, and never substitutes for the append-only audit log. In both
venues, a newly appended non-replay row receives the same three-second neutral background fade; initial and replayed history never receives
that cue. Reduced-motion mode preserves a static bounded tint, and shared typography keeps every log label and annotation at or above the
caption-size floor. Both venues render the same newest-first virtualized Activity list with millisecond timestamps, 250 ms update batches, bounded source buffers and a fixed reading snapshot while browsing history. A contextual new-events action replaces the persistent live-tail button. English and Korean share these controls; source authority, durable retention and Waterfall ordering remain unchanged. The [Activity presentation contract](../interfaces/console-evidence-and-resilience.md) owns the exact bounds and interaction rules.

Completed conversation review follows the same split. Interactive local transport can publish the
bounded Bragi `object.turn` envelope, but it does not fabricate a reviewer or durable proposal
store. The deployed headless runtime records deterministic ineligible/unsupported reasons and uses
the Azure reviewer only when two distinct model families resolve. PostgreSQL holds restart-safe
review and draft state; the production Operator API projects those rows without sharing process memory
or adding an approval endpoint.

Local semantic-turn preparation derives a stable outbox namespace from the canonical checkout root.
Concurrent worktrees therefore cannot claim or replay each other's Operator outbox rows even when
they share the same loopback PostgreSQL instance. Deployment continues to supply its service-owned
namespace through protected configuration.

Approval decision delivery also keeps one shape across restarts. Production records the signed A1
decision in PostgreSQL before publishing it, checkpoints delivery attempts, and drains eligible
undelivered receipts at startup and on a periodic loop. Terminal delivered or abandoned receipts
never regress, and shutdown stops recovery before closing the event transport. Deployment can tune
the interval, publish timeout, and total attempt ceiling through
`FDAI_HIL_DECISION_RECOVERY_INTERVAL_SECONDS`,
`FDAI_HIL_DECISION_PUBLISH_TIMEOUT_SECONDS`, and
`FDAI_HIL_DECISION_MAX_DELIVERY_ATTEMPTS`. Tests use the same registry contract with an in-memory
store and publisher; interactive local never invents an approver or bypasses signed callback auth.

Headless Bragi semantic routing uses the same bound embedding capability as T1. Deployments may set
`FDAI_AGENT_SEMANTIC_COSINE_THRESHOLD` and `FDAI_AGENT_SEMANTIC_MARGIN_THRESHOLD`; invalid values
fail startup. Without an embedding binding the port keeps deterministic explicit, read-intent, and
domain routing. Embedding is a conversational fallback only and never enters typed action traffic.

Semantic query planning follows the same tier contract in every venue. Core uses resolved narrator
or `t1.judge` candidates for the initial frame and plan proposals. It may retry the failed stage
once with a separately resolved T2 reasoner only when the T1 proposal is unavailable or fails
deterministic validation. A valid clarification, scope denial, or evidence hold never changes model
tier. Missing T1 capacity makes semantic planning unavailable; it never starts with T2.

### Azure-backed integrations

| Subsystem | Status | Gap |
|-----------|--------|-----|
| Permission-aware Azure observation | Local and deployment use the same registered source catalog, due gate, bounded provider probes, PostgreSQL result state, and Agent Activity contract | Runtime validation remains open until governed local and deployed runs prove the same catalog digest and source outcomes |
| OHL independent effect observation | Deployment binds VM Scale Set and VM-start collectors to a Key Vault-backed Ed25519 seed, the FinOps and Resilience executor credential lineages respectively, and distinct observer, source, and verifier lineages; the Core workload receives the inventory-reader Managed Identity only as the independent observation source, and disabling the binding removes that exact extra identity | Local interactive stays unbound; fixture tests may inject deterministic keys, and governed deployed mailbox evidence remains open |
| Azure Monitor Logs KQL | Production and local adapters share `AzureLogAnalyticsQueryProvider` | Requires server-owned `FDAI_MONITOR_WORKSPACE_ID`; explicit `query_log` fails closed when unavailable |
| Managed Identity token (`WorkloadIdentity`) | Deployed adapter exists | interactive local publishes to the deployed executor; fixture tests may use a local issuer |
| Governed execution backend | Provider-neutral Protocol, profile registry, durable PostgreSQL ledger, bubblewrap/VM adapters, and Azure Container Apps Job adapter exist | profiles are disabled by default; local interactive has no executor binding, and live Azure Job evidence remains required before promotion |
| Browser evidence | Provider-neutral contracts, optional Playwright adapter, PostgreSQL artifacts, and GET-only inspection exist | unbound by default; interactive local has no executor identity and renders unavailable until an isolated restricted-egress browser runtime and exact origin policies are configured |
| Key Vault secret provider (`SecretProvider`) | deployment injects Key Vault references | interactive adapters use environment references; fixture values remain test-only |
| GitOps PR publisher and workflow tools | Real GitHub adapters exist; protected Core configuration exposes a default-off `workflow_tools_enforce` input only inside the enabled stewardship GitOps binding | interactive execution uses the configured adapter; recording publishers are test-only, and setting the input does not promote an ActionType or grant effect authority |
The [Permission-Aware Observation Campaign](../operations/observation-campaign.md) coordinates
periodic coverage checks for inventory, Activity Log, Resource and Service Health, metrics, Log
Analytics, guest-log, network, cost, and recovery sources. The authoritative inventory CLI owns
full reconciliation. Full-stack local and deployment run the same source catalog and due-checked
CLIs. Local PostgreSQL and the approved local read credential replace their managed deployment
bindings without changing scheduling, cursor, normalization, or evidence semantics. The Operator
API reads promoted PostgreSQL state and never owns an in-process inventory or log refresh.
The local graph default is 500 resources plus the synthetic subscription root. Larger inventories
set `truncated=true` instead of silently claiming complete coverage.
Local projection preserves discovered relationships only when the link type is registered, both
endpoint ids are selected, and the endpoint types match their resource records. An exact
type-matching duplicate of an already projected relationship is an idempotent no-op. Unknown,
mismatched, dangling, self, conflicting duplicate, and over-limit links are dropped with a
count-only warning; the complete resource snapshot remains available and reports `truncated=true`.
If the Resource Graph CLI extension or ARG request is unavailable, local discovery falls back to
core `az resource list`. The fallback preserves registered resource coverage but may report a
partial graph because that command does not return relationship-bearing properties for every type.

## Parity Contract (MUST)

Every seam that touches an out-of-process dependency MUST provide:

1. **A Protocol in `shared/providers/`** - the neutral wire contract. `core/` imports the
   Protocol only. This already holds for `EventBus`, `StateStore`, `SecretProvider`,
   `WorkloadIdentity`, `Inventory`, and the LLM seams (`EmbeddingModel`,
   `CrossCheckModel`, `VerifierPolicy`, `GroundingSource`).
2. **A test-fake implementation** - deterministic, in-process, and secret-free. It is selected
  only by automated tests or committed mock/example applications through an explicit fixture
  builder, never by the interactive local Console.
3. **A runtime adapter** - the interactive profile may use a bounded local adapter for transport
  and SSE while Azure adapters remain under `delivery/azure/` (never `core/`). Adapter selection
  does not enable or disable the Pantheon.
4. **Fail-fast or unavailable in the mismatch case** - an interactive or deployed runtime never
  falls back to a test fake. A required startup source fails startup; an optional read panel
  renders unavailable. Silent fallback is **prohibited** (matches the "no HIL-silent fallback" rule in
   [llm-strategy.md § Bootstrap Provisioner](../architecture/llm-strategy.md#bootstrap-provisioner)).

Every test that exercises the pipeline runs in mode (1)+(2) so the CI parity gate never
needs an Azure token.

Automated action tests wait for the agent run to reach its expected terminal state; an observed
intermediate state such as `verdicted` does not count as completion. CI also disables narrator
endpoint auto-open so deterministic parity tests never invoke Azure CLI or change firewall rules.

Execution backend parity follows the same rule. Automated tests may bind the in-memory ledger and
mock HTTP transport. Interactive local may inspect a disabled profile through a shadow health or
plan probe, but it does not submit work or receive Thor's identity. Deployment binds the same
provider-neutral coordinator to PostgreSQL and the injected executor `WorkloadIdentity`; the Azure
adapter remains under `delivery/azure/`. See
[Governed Execution Backends](../interfaces/execution-backends.md).

The semantic authentication receipt reference follows the same parity rule: the Operator emits the optional content-free `authentication_receipt_ref` in `operator-core-request` 1.9.0 only when `FDAI_SEMANTIC_AUTHENTICATION_RECEIPT_REF_ENABLED` is on. The setting defaults off, and with it off every envelope keeps its earlier version and bytes. Enable it only after a Core that accepts 1.9.0 is deployed. The reference grants no authority by itself. With the setting on, the Operator API and the channel edge retain the content-free receipt for each semantic request before they send the reference, and the verifier checks `case-history-read` against the receipt retained for that exact request. With it off, Pattern reads still fail closed.

The Trial expiry watermark follows the same rule. Local and deployed Core both publish their
resolved notice into their own `licensing_entitlement_state` row, and every Operator stamps it
on authenticated responses the same way. A verified local issuer workstation publishes `none`;
any other local checkout shows the same watermark as a deployment without an entitlement. No
venue, test fake, or setting suppresses it.

The development [Hub-managed lifecycle](hub-managed-lifecycle.md) follows the same rule.
Installation path is an independent axis: a Hub-managed installation binds the same authoritative
sources, contracts, and runtime-scope receipts as a source or offline-package installation, and its
lifecycle agents never change control-plane behavior. The independent `infra/lifecycle-agent` root
creates only the Agent identity/federation, exact API role, durable state and namespace-scoped
workload permissions. It receives no Azure managed-resource role and remains disabled until the
installation's enrollment, ownership, signed inputs and Plan are independently complete.

Code-security review and pack views read the same `state_kv` rows locally and when deployed,
declared as durable operational-state sources at `/code-security/reviews` and
`/code-security/packs`. The only venue difference is the identity for LLM lens calls: deployments
use the managed identity, and local runs use `--lens-identity azure-cli`.
Repository registrations and Console scan requests are also `state_kv` rows, served at
`/code-security/repositories` and `/code-security/scan-requests` in both venues, and issue
summaries are served at `/code-security/issues`. The scan-request
and scheduled workers are the same bounded batches in both venues. The local full-stack supervisor
and the deployed scanner-worker workload run the same `serve-workers` command from the scan runner
image. It checks queued requests every 5 seconds and enabled repository revisions every 5 minutes
by default, records a shared heartbeat, and serializes each batch. Registration performs one
initial scan, while later schedule cycles scan only a changed exact revision. Venue-specific
composition supplies the database role, scanner cache, GitHub read identity, work root, and event
transport; neither venue changes the request, review, or authority contracts.

## Deployer-Scoped LLM Provisioning

Protected full plans that can change cognitive deployments run the resolver and seal its exact manifest for apply. Terraform creates each provider account only when that publisher has a resolved capability, so a partner-only result keeps Foundry and does not request Azure OpenAI account quota. A development-gateway targeted plan still resolves the current capability map to preserve existing dependencies. Completeness findings remain non-blocking because its target set contains no cognitive deployment.

![Deployer-Scoped LLM Provisioning. The main stages are [terraform apply\], az account show / + resolve deployer principal, Bootstrap audit entry: / deployer_object_id, sub, region, read rule-catalog/llm-registry.yaml, query Azure catalog: / Foundry / AOAI SKUs available / in var.region, deployer has / Cognitive Services Contributor / on target subscription?, emit warning: / skip LLM provisioning / mark T2 capability = HIL-only, preferred family available / AND deployer sub has quota?, mark this capability HIL-only / continue with remaining, provision deployment / cap_tpm from registry, mixed-model invariant: / primary.publisher != secondary.publisher?, abort with clear error / (fork must expand preferences).](../../diagrams/generated/fdai-roadmap-deployment-dev-and-deploy-parity-01.en.svg)

**Deployer permission gates** (checked by the resolver before touching the catalog):

| Check | Failure mode | Follow-up |
|-------|--------------|-----------|
| `az account show` returns a signed-in principal | abort - deployer must run `az login` | one-line diagnostic |
| Principal has `Cognitive Services Contributor` (or `Owner`) on the target subscription | skip LLM provisioning, mark all `t2.*` and `t1.judge` capabilities as `hil-only`, emit warning | fork can grant the role and re-run |
| Region exposes at least one family from each capability's preferences | mark just the affected capability `hil-only`, warn | fork can expand preferences in `llm-registry.yaml` and re-run |
| Deployer's subscription has quota for the requested `capacity_tpm` | reduce to the largest available capacity ≥ 20% of requested; refuse below that | fork requests quota increase |
| Mixed-model invariant (`t2.reasoner.primary.publisher != t2.reasoner.secondary.publisher`) after resolution | **abort** - do NOT partially deploy a T2 tier that would fail the quality gate | fork adjusts preferences |

The resolver artifact contains the deployer's `object_id`, subscription, region, resolved capability map, and reasons. Identical registry + catalog + permission + quota inputs produce
identical JSON. The resolver caller owns appending that evidence to the audit store.

## Work Plan (phased, additive)

The complete phased plan is in [Development and Deployment Parity Work Plan](dev-and-deploy-parity-work-plan.md).

## Fork-side overrides

Use the [deployment fork override reference](../../reference/deployment-fork-overrides.md) to keep
tenant values and provider-specific bindings outside the upstream repository.

## Verification Gates

Each work item MUST be provable at CI time:

- The explicit fixture profile imports zero `delivery.azure.*` modules. Interactive local uses the
  Azure adapters selected by its authoritative profile.
- Identical input, App Roles, promotion state, and risk configuration produce the same local and
  deployed verdict and Process transition.
- A full-authority development profile is selected independently from the local/deployed venue.
  Both venues require the same immutable profile, current authoritative binding source, Owner
  check, distinct executor, and exact-action confirmation. An unbound local helper never substitutes
  synthetic scope or safeguard receipts, and an unbound deployment remains on the ordinary
  multi-operator path or fails closed when the profile was explicitly selected.
- The single-operator production approval profile is also venue-independent. Local and deployed
  runs apply the same Core decision rule, and neither venue may select it without an approval
  policy revision that names the operator.
- Interactive local starts all 15 agents by default. It uses Azure transport when Event Hubs is
  configured and bounded in-process EventBus/SSE otherwise, without recording/in-memory executors.
- Terraform plan with `enable_llm=false` succeeds on a fresh subscription with only
  `Reader` role - proving the LLM module is truly opt-in.
- Every `infra/services/*` root initializes offline and passes `terraform validate` with the
  CI-pinned Terraform. These roots are deployed by `service-deploy.yml` and packaged in every
  offline kit, so a configuration error fails in CI instead of during deployment.
- Every Terraform root included in one offline deployment kit selects the same AzureRM and Random
  provider versions. The mirror stores each shared provider archive once while every root retains
  its own reviewed lock and hash set.
- Resolver dry-run against a recorded region catalog produces a stable
  `resolved-models.json` hash - proving idempotency.

## Related docs

| To learn about | Read |
|----------------|------|
| Delivery status and remaining work | [Implementation ledger](../../roadmap-implementation/deployment/dev-and-deploy-parity.md) |
| Shared Workflow validation context used by local and deployed Operator API | [Process Automation](../decisioning/process-automation.md#71-shared-validation-owner-design) |
