# `infra/`

Infrastructure as Code - Terraform (HCL).

Renders the four CSP-neutrality contracts (event bus / runtime / secret / workload
identity) into Azure resources. Entry command: `terraform apply` per
[docs/roadmap/deployment/deploy-and-onboard.md](../docs/roadmap/deployment/deploy-and-onboard.md).

## Direct development path (`azd`)

For a public-network development environment, [`azure.yaml`](../azure.yaml) drives this Terraform
through the Azure Developer CLI. [`scripts/deployment/azure/azd-up.sh`](https://github.com/dotnetpower/fdai/blob/68d2b06b9568f35a92428a00fd1daf81e3261053/_archive/python/scripts/deployment/azure/azd-up.sh)
(or `make azd-up`) reads the active `az login` context in a terminal, displays its subscription and
tenant, and asks whether to deploy in `koreacentral` or another available region. Empty input and
`n` cancel without mutation. An explicit `y` or alternate region runs the confirmed flow:

1. registers the required Azure resource providers and temporarily grants the signed-in deployer
  the model-provisioning role;
2. provisions the public development platform with every image-backed Job omitted;
3. builds the exact committed Core source and resolved model manifest in deployment-owned ACR;
4. opens one temporary PostgreSQL `/32` rule, applies all migrations, materializes the authoritative
  catalogs, and removes the rule;
5. applies the independent Core Terraform root from an exact saved plan, enables the scheduled
  jobs with the digest-pinned image, and verifies Core and initial inventory health. The root
  stack currently has no canary Job.

The wrapper creates the `fdai-dev` azd environment when needed. Set `FDAI_AZD_ENVIRONMENT`,
`FDAI_AZURE_REGION`, or `FDAI_AZURE_REGION_SHORT` to override its generic defaults. It derives a
stable six-character subscription hash for globally scoped names and keeps local Terraform state
and generated inputs under the gitignored mode-`0700` `.fdai/deploy/` directory. Apply requires a
clean checkout so the image tag and source archive refer to the same commit.
The first stage therefore has no dependency on a previously published Core image. The second
platform apply creates the selected Jobs only after the deployment-owned ACR digest exists.

Non-interactive callers continue to supply `AZURE_SUBSCRIPTION_ID` and `AZURE_TENANT_ID` together.
They set `FDAI_AZD_CONFIRM=0` for preview or `FDAI_AZD_CONFIRM=1` for deployment; the script never
infers a non-interactive target from ambient Azure CLI state. If the interactive Azure Developer
CLI session is absent, the wrapper starts its tenant-bound sign-in within the same command.

This path is not the private subscription-genesis product. A private deployment first needs the
ops network, state backend, deployment identity, and attested runner described in
[`bootstrap/`](bootstrap/). The target one-operation experience is the resumable `fdaictl onboard`
flow in [Subscription Genesis Provisioning](../docs/roadmap/deployment/subscription-genesis-provisioning.md).

[`azure.yaml`](../azure.yaml) intentionally has no `services` block. Bare `azd provision` and
`azd up` therefore manage only the platform root. The wrapper explicitly composes the independent
Core root; the other four services, Console, private networking, staging, and production remain on
their protected workflows.

Direct Terraform plans require `core_image` to reference an FDAI image built from the repository
Dockerfile. The variable rejects the former `mcr.microsoft.com/azure-cli` bootstrap placeholder.
The independent Core Container App keeps one replica and exposes internal `/live` and `/ready`
probes. FDAI images contain no Python and the old `python -m fdai.delivery.*` runners were removed,
so the root Terraform stack has no runner for these jobs: canary, rule watcher, provider schema,
scheduler tick, automation blueprint, analyzer tick, SLO burn, forecast tick, browser evidence
cleanup, operational history lifecycle, observation campaign, WARA assessment, DB-DR drill, and the
three measurement jobs. Their variables default to empty or `false`, and any other value is rejected
at plan time. `vm_task_enabled` no longer creates the scheduler Job. Operational-history archive
storage is unaffected; only its lifecycle Job is off. The Core service runs its own in-process
observation loop, which isn't claimed to be equivalent to the old observation campaign. `enable_operator_api` and
`enable_document_ingestion_workloads` are blocked the same way when they would create a workload:
their migration Jobs run `alembic`, which no FDAI image contains.

Production plans also require PostgreSQL `ZoneRedundant` high availability,
35-day geo-redundant backup, and signed human approval delivery. Supply the human approval URL and
32+ character HMAC secret through CI secrets; Terraform stores them in Key
Vault and never writes populated values to this repository.

Environment values (subscription id, tenant id, resource group, etc.) are supplied
at apply time via env vars / tfvars files that are **never committed** - the repo
stays customer-agnostic per
[generic-scope.instructions.md](../.github/instructions/generic-scope.instructions.md).

### Governed A3-E evidence target

[`a3e-evidence-target/`](a3e-evidence-target/) is a separate plan-only root for one disposable,
private development VM used by the governed standing-authorization and cross-path safeguard
campaigns. It references an existing protected holding resource group, separates executor and
observer identities, and limits the executor to VM read, start, and deallocate actions. It does not
grant promotion or effect authority. Local previews cannot be applied; exact-plan approval,
deallocation, campaign effects, rollback, and cleanup remain separate governed stages.

## Module Layout

Every provisioned concern lives in **one module per seam** under `modules/`, following
the same DI pattern the Python code uses:

```
infra/
├── main.tf                 # composition root - picks a sub-module per seam
├── variables.tf            # workload="fdai", env, region, kind selectors
├── outputs.tf              # cross-module contract outputs
├── a3e-evidence-target/    # isolated plan-only VM for governed evidence
├── modules/
│   ├── resource-group/         # rg-fdai
│   ├── identity/               # id-fdai-executor
│   ├── compute/
│   │   └── container-apps/     # default runtime
│   ├── state-store/
│   │   └── postgres-flex/      # default (audit + pgvector)
│   ├── event-bus/
│   │   └── event-hubs-kafka/   # default (Kafka wire on :9093)
│   ├── secret-store/
│   │   └── key-vault/          # default (Container Apps native secret + KV reference)
│   ├── storage/
│   │   └── adls-gen2/           # opt-in governed document source + artifacts (HNS)
│   ├── ingestion-gateway/
│   │   └── container-app/       # opt-in upload API + internal worker/ClamAV + migration job
│   ├── vm-task-host/            # opt-in custom Linux/GPU VM cloud-init profile
│   ├── vm-task-rbac/            # target-VM-scoped Managed Run Command RBAC
│   ├── aks-app-rbac/            # opt-in restart and replica count of apps in one AKS cluster
│   └── observability/
│       └── log-analytics/      # default (App Insights binds to this workspace)
└── envs/                       # per-env tfvars (git-ignored)
    ├── dev/
    ├── staging/
    └── prod/
```

Approved Azure-internal alternates for each seam (AKS, Cosmos, ESO, ...) are catalogued in
[docs/roadmap/architecture/csp-neutrality.md § Approved Alternative Azure Implementations](../docs/roadmap/architecture/csp-neutrality.md#approved-alternative-azure-implementations).
Alternates land as **sibling sub-modules** (e.g. `modules/compute/aks/`) when a real need
arises; each MUST honor the standard output contract below so callers stay swap-blind.

### Governed Python task host

[`modules/vm-task-host/`](modules/vm-task-host/) and
[`modules/vm-task-rbac/`](modules/vm-task-rbac/) are opt-in helpers for a custom
Linux or GPU VM. They do not create or start the VM. A downstream composition
passes the host module's `cloud_init_base64` to
`azurerm_linux_virtual_machine.custom_data`, then passes the created VM id and
executor principal id to the separate RBAC module. The split avoids a Terraform
dependency cycle between VM creation and target-scoped role assignment.

The cloud-init profile creates a locked, non-root `fdai-task` account, private
content-addressed task directories, and a root-owned systemd launcher. The
launcher keeps source read-only, confines output to one run directory, blocks
privilege escalation and host credential paths, and maps declared network,
process, filesystem-write, and GPU capabilities into systemd sandbox
properties. It verifies the configured Python executable but installs no
package, driver, CUDA runtime, or Python module.
Those dependencies belong in the approved VM image. The custom role allows VM
read and `virtualMachines/runCommands` read/write/delete only. It doesn't grant
VM lifecycle, network, disk, role-management, or subscription permissions.

```hcl
module "vm_task_host" {
  source = "./modules/vm-task-host"
}

resource "azurerm_linux_virtual_machine" "gpu" {
  # VM image, size, network, identity, and naming stay caller-owned.
  custom_data = module.vm_task_host.cloud_init_base64
  tags        = merge(local.tags, module.vm_task_host.inventory_tags)
}

module "vm_task_rbac" {
  source = "./modules/vm-task-rbac"

  virtual_machine_id    = azurerm_linux_virtual_machine.gpu.id
  executor_principal_id = module.identity.principal_id
}
```

### Apps in an AKS cluster

[`modules/aks-app-rbac/`](modules/aks-app-rbac/) is an opt-in helper that lets the
executor restart apps in one AKS cluster and change their replica count. The cluster
needs Entra sign-in with Azure RBAC for Kubernetes. The custom role reads and writes
Deployments and reads autoscalers. It can't read secrets or change any other object,
which the built-in writer role of AKS can. Core also needs `Azure Kubernetes Service
Cluster User Role` and `Azure Kubernetes Service RBAC Reader` on the cluster to find
the apps and to check the result.

```hcl
module "aks_app_rbac" {
  source = "./modules/aks-app-rbac"

  cluster_id            = azurerm_kubernetes_cluster.shop.id
  executor_principal_id = module.executor_identity.principal_id
}
```

A replica change starts only after its undo was seen to work. To allow that test on
the apps of a cluster, tag the cluster with `fdai-drill = "allowed"`.

## Standard Output Contract (per module)

Every module exposes a **canonical output shape** so `main.tf` can compose modules without
branching on which alternate was picked. Each module returns as few of these fields as its
concern requires; missing fields are unset, not defaulted, so a downstream consumer either
uses them or does not.

| Output | Shape | Example |
|--------|-------|---------|
| `endpoint` | string | `evhns-fdai.servicebus.windows.net:9093` |
| `identity_resource_id` | string | Azure resource id of a managed identity |
| `identity_principal_id` | string | OID of the same identity (for role assignments) |
| `secret_ref_envelope` | object | `{ vault_name, secret_name, key_vault_reference }` |
| `topics` | list(string) | day-zero: `["fdai.change.events", "fdai.dr.events", "fdai.finops.events"]` |
| `connection_string_ref` | string | pointer to a Key Vault secret; **never the raw value** |
| `log_workspace_id` | string | Log Analytics workspace resource id |
| `log_workspace_customer_id` | string | Log Analytics workspace customer GUID (auto-wired into the core app for metric KQL and the Operator API for bounded Command Deck KQL as `FDAI_MONITOR_WORKSPACE_ID`) |
| `admin_group_object_id_ref` | string | env-var name that carries the Entra group OID |

Values are always **references**, never raw secrets: any `*_ref` field points at a Key Vault
secret or an env-var name whose value the app resolves at runtime via the injected
`SecretProvider` - see
[csp-neutrality.md § Secret Contract](../docs/roadmap/architecture/csp-neutrality.md#3-secret-contract---environment--k8s-secret).

## Metric analyzer tick and Prometheus

The reference threshold analyzers ([services/core-control-plane/src/fdai/core/investigation/analyzers.py](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/crates/core/fdai-domain-core/src/migrated/investigation/analyzers.rs))
never fire on their own - a periodic tick has to invoke them. The root stack currently has no runner
for that tick, so no analyzer Container Apps Job is created, and neither are its AKS
detection-readiness observations or trace-continuity checks. Full latency analysis:
[docs/roadmap/rules-and-detection/observability-and-detection.md](../docs/roadmap/rules-and-detection/observability-and-detection.md).

| Variable | Type | Purpose |
|----------|------|---------|
| `analyzer_tick_cron_expression` | string | Cron for the tick job. Default: `""`. No runner is available, so only an empty value is accepted. |
| `analyzer_targets_json` | string | Optional JSON array of `{"resource_id", "kind", "provider_resource_id"?}` targets. `resource_id` is the logical ontology identity. `provider_resource_id` is the exact metric-query identity and is required for a metric-backed target when inventory is unavailable. `kind` MUST be one of `aks_cluster` / `mysql_flexible_server` / `azure_openai` / `application_gateway` / `api_management`. Empty uses durable inventory and exits quietly only when both sources have no supported targets. |
| `trace_topologies_json` | string | Optional JSON array of `{"topology_ref", "resource_ref", "expected_hops"}` declarations. Empty disables trace-continuity checks without changing the metric analyzers. |
| `analyzer_window_seconds` | string | Look-back window per analyzer per tick. Empty -> CLI default (300 s). |
| `trace_window_seconds` | string | Trace-continuity detection window. One window yields at most one detected issue, so it MUST stay several times shorter than the correlation window. Empty -> analyzer window. |
| `analyzer_budget_seconds` | string | Coordinator time budget; over this the outcome is `BUDGET_EXCEEDED`. Empty -> CLI default (60 s). |
| `prometheus_endpoint` | string | Base URL of a Prometheus-compatible query API (AKS Managed Prometheus, self-hosted Prom, Thanos, Cortex, Mimir). It is available to explicitly composed metric consumers. The inventory-backed analyzer doesn't treat Azure Managed Prometheus's cluster-name alias as an exact ARM identity and therefore keeps the Azure Monitor Logs route unless an injected query catalog preserves an exact `resource_id` label. |
| `prometheus_audience` | string | OIDC audience for the Prometheus bearer token. AKS Managed Prometheus with AAD requires `https://prometheus.monitor.azure.com`. Empty -> unauthenticated Prom. |

**Latency envelope when a tick runs with these (not available in the root stack today):**

- AKS-scoped analyzer metrics use Azure Monitor Logs by default. An explicitly composed Prometheus
  query catalog may provide ~15-60 s detection only when every series preserves the exact
  inventory `resource_id`.
- Non-AKS resources (App Gateway, MySQL, Azure OpenAI, APIM): ~2-5 min
  (Azure Monitor Logs KQL ingestion floor - not a tunable).
- Event-based paths (`KubeEvents`, Activity Log, forwarded diagnostics via
  the Kafka bus): unchanged, sub-second (already event-driven).

Azure resource writes and deletes use a dedicated `fdai.inventory.raw` Event Hub.
A subscription-scoped Event Grid subscription delivers with the inventory
user-assigned managed identity, while Event Hubs local authentication remains
disabled. The core normalizes that raw stream into the canonical change topic
for Huginn. The Inventory Container Apps Job runs
`/app/fdai-core-control-plane --sync-inventory-once` every five minutes by default
(`inventory_cron_expression = "*/5 * * * *"`). Every run is a full Resource Graph scan with no due
check and no change drain, and the Job doesn't read the `FDAI_INVENTORY_*` or `FDAI_KUBERNETES_*`
settings.
The job keeps the inventory read-only identity; the core receives no job-start role.
After an authorized apply, the deployment workflow reads the Job back and verifies that its
inventory container uses the exact digest-pinned Core image selected by the protected plan.
Terraform exposes primary and auxiliary Event Hub names separately through
`event_bus_topics` and `event_bus_auxiliary_topics`; local runtime preparation
uses the auxiliary output to bind `FDAI_INVENTORY_RAW_TOPIC` only after that
topic is present in the applied state.

See [envs/dev.tfvars.example](envs/dev.tfvars.example) for the full commented example.

## Naming

Every resource name follows the CAF convention in
[deploy-and-onboard.md § Resource Naming Convention](../docs/roadmap/deployment/deploy-and-onboard.md#resource-naming-convention).
The workload token is the fixed literal `fdai`; the default resource group is
`rg-fdai`. Modules MUST NOT compute names from a random string or a subscription
hash - a rename is a Terraform diff, not a mystery.

## Implemented layout

The `modules/` directory contains the Azure day-zero resource seams, and `envs/` contains
parameter examples for development, staging, and production. The ops/hub bootstrap for
private-everything tenants lives under `bootstrap/`. Keep this README and the deployment
roadmap synchronized whenever a module, environment parameter, or bootstrap stage changes
([coding-conventions.instructions.md § Documentation Workflow](../.github/instructions/coding-conventions.instructions.md#documentation-workflow)).

## Configuration tests

`services_rs/core-control-plane/tests/*.tftest.hcl` assert the **planned configuration**, not the source text. Each file declares
`mock_provider` blocks, so the plan graph is evaluated with synthetic provider responses and no
subscription, credentials, or network are required - the same posture a disconnected tenant has.

```bash
terraform -chdir=infra init -backend=false
terraform -chdir=infra test
```

CI runs the same command in the `terraform-validate` job. Use a configuration test whenever a
`count`, `for_each`, or conditional expression decides whether a resource exists: a Python test can
only prove the text is present, while a run block proves the resource is planned. Keep every value
in a test file synthetic
([generic-scope.instructions.md](../.github/instructions/generic-scope.instructions.md)).

## Security scan exceptions

The `terraform-validate` job in `.github/workflows/ci.yml` runs Trivy and Checkov as blocking
checks after Terraform validation, without a repository-wide baseline, when infrastructure or its
CI controls change.
An intentional exception stays next to the exact resource and check. Its comment must identify
the implemented compensating control, production gate, provider limitation, or managed-service
constraint. A new detected issue (`finding`) therefore fails CI unless the source either implements
the control or records a narrow, reviewable exception.

Conditional development paths remain bounded by `production-gates.tf`. For example, production
requires private networking and private PostgreSQL, while the documented Key Vault teardown
profile remains purgeable with seven-day soft delete. Inline exceptions do not authorize a plan;
the Terraform checks remain authoritative for the selected environment.
