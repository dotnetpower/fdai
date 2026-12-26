---
title: Governed Telemetry Observability
---
# Governed Telemetry Observability

FDAI observes Azure diagnostic settings, multi-workspace Log Analytics, Application Insights, and
enrolled open-source telemetry backends through a single credential-holding query gateway. Every
query is bounded by an approved scope envelope, pre-query privacy governance, deterministic query
guards, and persistent operator denial tracking.

> **Authority boundary:** Discovery records meaning, never authority
> ([Ontology Structural Model](ontology-structural-model.md)). Discovered tags, ConfigMaps,
> diagnostic destinations, or external URLs are stored as unverified hints and never receive
> bearer tokens or bypass the approved tenant, subscription, and resource-group envelope.
>
> **Implementation status:** Delivery scope, evidence, and remaining waves are tracked in the
> [implementation ledger](../../roadmap-implementation/architecture/governed-telemetry-observability.md).

## Design at a glance

Azure resources emit telemetry across multiple paths: per-resource `diagnosticSettings` (legacy
`AzureDiagnostics` or resource-specific tables), Workspace-based and Classic Application Insights,
Data Collection Rules (DCR) writing custom `*_CL` tables, platform metrics, Activity Log, and
optional open-source stacks (Prometheus, Grafana Loki, Tempo, Managed Grafana). FDAI unifies
these behind a zero-I/O domain policy kernel (`fdai-domain-core::telemetry_governance`) and a
single runtime gateway (`core-control-plane::telemetry_gateway`).

## Security and privacy invariants

All observability paths enforce six non-negotiable boundaries:

1. **Discovery never grants authority:** Auto-detected resource groups, `hidden-link` tags,
   Container Apps environment settings, AKS `omsagent` IDs, and OSS shipper targets are recorded as
   unverified hints. Runtime I/O intersects hints with an explicitly approved envelope and fixed
   official host allowlists (`api.loganalytics.io`, `api.applicationinsights.io`,
   `management.azure.com`) or explicitly enrolled and pinned OSS endpoints.
2. **Positive allowlist projections (L1):** Privacy protection never relies on `project-away`
   blacklists or unsalted hashes. L1 queries emit version-pinned positive `project` allowlists
   excluding dynamic/free-text columns by default, with gateway-side ephemeral session-keyed HMAC
   when pseudonymization is required.
3. **Cohort-safe aggregation (L2):** Aggregate-only queries restrict grouping to approved
   low-cardinality dimensions, enforce minimum cohort suppression (`k-anonymity`, `count < 5`),
   use coarse time bins (`>= 5m`), and cap per-investigation query counts against differencing.
4. **Fail-closed unknown sources (L3) and isolated break-glass (L4):** Unclassified custom tables
   and streams default to `L3` (`deny_governance_pii`) with zero data calls and no label-value
   enumeration. `L4` break-glass requires time-bounded human approval and forbids external LLM,
   local LLM, chat history persistence, caching, and file export. One signed-in Approver or Owner
   asks for the session, and another one opens it with exactly the requested terms within 15 minutes.
   Only the person who asked can use it. In the same way, nobody promotes a recipe that they
   proposed. No setting turns these two rules off, so an installation with one operator can't do either.
5. **Truthful partial and error semantics:** Azure Log Analytics can return `HTTP 200` with
   `PartialError` or truncation metadata. The gateway parses body error fields and propagates
   `partial_result`, `diagnostic_warming_up`, `governance_restricted_pii`, `ampls_blocked`, or
   `suppressed_by_operator_denial` rather than reporting zero rows as healthy.
6. **Additive RBAC awareness:** Because Azure RBAC is additive, `NotActions` cannot remove grants
   from other roles. High-privacy deployments narrow workspace query scopes to explicit tables or
   Resource-Centric queries and isolate Storage archive data actions on a separate opt-in identity.

## Privacy governance levels (L0-L4)

Policy rules live in `config/telemetry-privacy-policy.yaml` and are evaluated before provider I/O:

| Level | Policy mode | Pre-query enforcement | LLM context | Receipt outcome |
|---|---|---|---|---|
| `L0` | `allow_full` | Bounded read-only query with post-read secret redaction | Redacted only | `observed_ok` |
| `L1` | `positive_projection` | Positive allowlist `project` columns; no `dynamic` free-text; session HMAC | Redacted only | `pii_columns_projected` |
| `L2` | `aggregate_only` | Approved low-cardinality dims, `bin >= 5m`, `k-anonymity` (`count < 5` masked) | Aggregates only | `governance_aggregate_only` |
| `L3` | `deny_governance_pii` | Zero network calls; default for unclassified custom tables and streams | Forbidden | `governance_restricted_pii` |
| `L4` | `hil_breakglass_only` | Time-bounded Approver/DPO approval; isolated operator masked view only | Forbidden (external and local) | `hil_privacy_exception_granted` |

## Query modes and deterministic guards

Query trust modes are strictly separated from FDAI's `T0/T1/T2` runtime tiers:

- **`QueryMode::ReviewedRecipe`:** Parameterized, reviewed recipes bound only by target resource,
  cutoff, timespan, and row/byte ceilings.
- **`QueryMode::SchemaAst`:** Structured AST compiled by Rust against cached Zero-Row `/metadata`
  and ARM `/tables` plan constraints (`Analytics` vs `Basic`/`Auxiliary`/`Archive`).
- **`QueryMode::GuardedAdhoc` (Wave 3):** Bounded ad-hoc queries validated by zero-I/O guards for
  read-only syntax, single-scope isolation (blocking `workspace()`, `app()`, `resource()`, `adx()`,
  `arg()`, `cluster()`), plan compatibility, and strict cost/time budgets.

Every returned payload is tagged `InputTrustOrigin::UntrustedLogPayload`, scrubbed by a
deterministic PII/secret redactor, and routed to HIL if unredactable sensitive data is detected.

## RG-scoped least privilege and denial ledger

When security policy grants `FDAI Reader` only to selected resource groups (`authorized_rg_envelope`):

- Background discovery stays inside the approved RG envelope and models out-of-scope VNet, LAW,
  DCR, or App Insights targets as `external_scope_stub (out_of_rg_boundary)` instead of broken links.
- Cross-RG or cross-subscription Log Analytics destinations route to Resource-Centric queries
  (`/v1/resources{armId}/query`) first; if the workspace requires workspace permissions, FDAI
  records `cross_rg_workspace_permission_required`.
- Activity Log queries narrow to authorized RG filters and fall back to ARG `resourcechanges`.

To prevent approval fatigue, `telemetry_permission_decision_ledger` keys requests by a
deterministic `permission_fingerprint` covering principal, tenant, scope, sorted actions, backend,
classification, `policy_revision`, and `role_assignment_etag`:

- **Operator denial dispositions:** `deny_permanent` (default), `deny_until_ttl`,
  `deny_with_downgrade` (for example, auto-downgrade to Resource-Centric or `L2`), and `deny_once`.
- **Transient error separation:** `401` auth failures, `429` throttling, `5xx`, and timeouts never
  enter the denial ledger, preventing permanent blindness from transient outages.
- **Re-evaluation triggers:** Denied items stop probing and never re-request unless an operator
  explicitly revokes the denial, external RBAC grants appear in preflight, or policy/role
  revisions invalidate the cached entry.

## Three-wave delivery roadmap

| Wave | Scope | Exit gate |
|---|---|---|
| **Wave 1 (Vertical Slice)** | Zero-I/O `telemetry_governance` kernel, `config/telemetry-privacy-policy.yaml`, IAM reader metadata actions, PostgreSQL denial/schema/receipt migration, `telemetry_gateway` single gateway, multi-LAW + App Insights core tables + `PartialError` parsing in `azure_log_observer`, `diagnosticSettings` + `hidden-link` in `azure_inventory_observer`, OPA `diagnostic_settings` projection, Bragi snapshot/denial/receipt grounding | Leakage (L1/L2/L3), SSRF, `PartialError`, `401/429` denial isolation, and no-re-request tests pass |
| **Wave 2 (Enterprise Dynamic Ops)** | Event Grid + ARG `resourcechanges` + Activity Log 3-way delta with periodic reconciliation/tombstones, 90-minute warming-up, `AzureDiagnostics` <-> `Dedicated` union, AMPLS `Private Only` separation, Classic App Insights, Basic/Aux/Archive plan routing, Console governance UI | Dynamic creation, mode switch, RG-scoped fallback, and AMPLS classification tests pass |
| **Wave 3 (OSS & Governed Evolution)** | Explicitly enrolled/pinned Prometheus (PromQL), `grafana_loki` (LogQL), Managed Grafana Proxy, Tempo, `QueryMode::GuardedAdhoc`, L4 isolated break-glass session, and Event-Bus + Authoritative Promotion Registry custom table recipe promotion | Multi-language guard, L4 isolation, and shadow-to-promotion governance tests pass |

## Related docs

| To learn about | Read |
|---|---|
| Implementation status and evidence | [Governed Telemetry Observability ledger](../../roadmap-implementation/architecture/governed-telemetry-observability.md) |
| Three-tier Azure IAM roles | [Azure IAM Permission Groups](azure-iam-permission-groups.md) |
| Ontology evidence boundaries | [Ontology Structural Model](ontology-structural-model.md) |
| CSP-neutral telemetry ports | [CSP Neutrality](csp-neutrality.md) |
| Data protection and PII HIL rules | [Security and Identity](security-and-identity.md) |
