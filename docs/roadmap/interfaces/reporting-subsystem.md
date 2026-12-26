---
title: Reporting Subsystem
---
# Reporting Subsystem

Declarative, extensible visualization pipeline that lets a fork build
"any report shape" - time-series overviews, top-N tables, cost
summaries, SLO burn boards, signal-feed rollups, security postmortems,
future FE experiments - **without changing the FE contract**. Everything
lives behind four registries (report / datasource / widget / format) and a YAML catalog; adding a
new report is a YAML file and adding a new data source is one Protocol implementation. A new
visualization shape requires both a pure backend builder and a reviewed SPA renderer.

The worker-owned document-intent envelope and its Core-private graph are not reporting data
sources. Their migration ownership and bootstrap wiring add no report, widget, renderer or write
route.

Core's private accepted installation-entitlement token and acceptance audit are not report
datasources. Their [licensing handoff](../deployment/hub-managed-lifecycle-entitlement.md)
adds no report route or Operator access to either table; the existing licensing notice remains
the presentation boundary. An acceptance receipt is not an operational result.

Read-only by contract. Every route is a `GET`; no widget executes
anything. The subsystem is the read half of the same console that never
holds the executor identity
([app-shape.instructions.md § Layer Boundaries](../../../.github/instructions/app-shape.instructions.md#layer-boundaries-security)).

Complements the survey of the industry reference in
[docs/internals/datadog-visualization-surface.md](../../internals/datadog-visualization-surface.md);
the shipping catalog here is a bounded, product-relevant subset.

Service table ownership also declares the Operator-owned `operator_workflow_authoring_audit` ledger. It records Workflow draft and binding commits, is not a report source, and adds no reporting projection.

The Core-owned `document_intent_projection`, `document_intent_transition`, and
`document_intent_resource` tables are likewise private intent/provenance storage, not registered
report datasources or operational results. The [intent SDK](../rules-and-detection/document-declared-intent-projection.md)
adds no report, widget, format, or route. Future report use needs an explicit datasource integration
with current source-access checks and evidence qualification; table ownership alone supplies neither.

The API-owned reference-content policy, request and policy-audit tables are not report sources.
Their Var/Saga/Muninn authorization/indexing path adds no reporting route or mutation authority;
reports cannot approve a policy or apply a reference generation.

The insert-only Operator semantic authentication receipt table is not a report source either. Operator route assembly wraps the semantic outbox with receipt retention only when `FDAI_SEMANTIC_AUTHENTICATION_RECEIPT_REF_ENABLED` is on, and the table adds no reporting projection, widget, or route.

The insert-only Operator `conversation_dialogue_snapshot` table is derived conversation context and is not a report source either; it adds no reporting projection, widget, or route. Its optional 1.12.0 request field and the opt-in T1 proposer add none either.
The Outcome Assurance read panel is likewise outside the reporting subsystem. It is an
authenticated `/kpi/outcome-assurance` projection rendered by the analytics routes, not a report
datasource, widget, format, or catalog entry.

## Why it exists
Test-context lifecycle controls are not reporting widgets. They share the Console shell and Operator route assembly, but their proposal, review, revocation, and status contracts stay in the conversation/test-context family.


The console pull-surface has always shipped one-off `ReadPanel`
handlers (KPI dashboard, audit log, HIL queue,
[operator-console.md](operator-console.md)). Every new "board" that a
fork wanted (cost, drift, DR-drill history) meant a new Python handler,
a new hand-shaped JSON, and a new FE renderer. That does not scale.

The reporting subsystem turns "new report" into a declarative YAML plus,
at most, a new datasource. The FE is a generic renderer keyed on
widget `type` - so a fork that wires a new datasource and drops in a
YAML gets a live board immediately, and the FE **does not change**.

## Architecture

![Architecture. The main stages are rule-catalog/reports/*.yaml, ReportCatalog, ReportEngine, WidgetRegistry, DataSourceRegistry, RenderedReport, FormatRegistry, GET /reports/id/render, Console SPA.](../../diagrams/generated/fdai-roadmap-interfaces-reporting-subsystem-01.en.svg)

Four registries, one engine:

- `ReportCatalog` - `id -> ReportSpec`, loaded from YAML.
- `DataSourceRegistry` - `name -> ReportDataSource` (async, read-only,
  I/O-bound).
- `WidgetRegistry` - `type -> WidgetBuilder` (sync, CPU-only, pure).
- `FormatRegistry` - `name -> FormatEncoder` (JSON / Markdown / CSV /
  ...).

The engine walks a `ReportSpec` in declaration order, hands each
widget's `QuerySpec` to the named datasource, and passes the returned
`DataSet` through the matching builder. **Per-widget errors are
isolated**: one broken source or bogus builder renders that widget with
`error` set and empty `data`; every other widget still renders.

Code map (see [project-structure.md](../architecture/project-structure.md)):

- `crates/core/fdai-domain-core/src/reporting/` - the whole engine (framework-neutral).
- `crates/core/fdai-domain-core/src/reporting/composition.py` - `default_reporting_engine`
  factory for fork composition roots.
- `services_rs/operator-service/src/` - the eight `GET` routes.
- `rule-catalog/reports/` - the YAML catalog + JSON Schema.

### Console SPA implementation status

The Console SPA now exposes **History > Reports** at `/reports` and a
canonical detail route at `/reports/<report-id>`. It reads the catalog and
runtime registry, renders declared variables as bounded controls, and sends
only `GET /reports/<id>/render` requests. The shared widget renderer accounts
for all 38 upstream types through
[`widget-capabilities.json`](../../../rule-catalog/reports/widget-capabilities.json):
37 render through reviewed semantic HTML, SVG, or CSS primitives, while
`iframe` is intentionally blocked on generated workflow surfaces. The
capability catalog is consumed by the SPA and exact-matched against the backend
registry in tests, so a new upstream builder cannot silently degrade to an
unavailable workflow UI.

A report that uses these registered visual types appears without an FE code
change. A newly invented visualization type still needs a reviewed renderer
in the SPA. The registry route is a capability diagnostic, not executable UI
code delivery. Until that renderer ships, the SPA shows an explicit
unavailable state instead of exposing raw JSON or guessing a presentation.

### Measured chaos result source

The Chaos Enforce Results report exposes completed fault-injection outcomes as
measured, read-only evidence. The scenario runner imports only a bounded report
that passes exact field, type, timestamp, size, and duplicate-key validation.
Core retains each result as a `report_signal`; this import does not create an
Incident, audit entry, trace, promotion decision, or auto-resolution claim. The
governed catalog runner and detection-latency driver now produce these records
only after `GovernedChaosExecutionAdapter` returns a measured experiment. A
refused, replayed, or untimed run does not create synthetic latency evidence.

The independent Operator Service reads those records through the
`operator_chaos_report_signal` security-barrier view. Its service role receives
`SELECT` on the view, not on Core's `report_signal` table. The report catalog
then advertises the source only when that reader is bound, and renders bounded
1-, 7-, or 30-day windows with explicit `synthetic: false` provenance and no
mutation authority. Live, Incident, Audit, and Trace screens keep their own
authoritative contracts instead of copying this observational evidence.

That grant pattern is recorded in the shared ownership manifest, which names one
write owner per table. A table this subsystem neither writes nor projects, such as
the Core-owned `licensing_trial` singleton, appears there without becoming a report
source: the manifest defines ownership, not reporting visibility.

## Widget catalog

36 upstream builders across nine families, plus the engine-special `group` and
`tabs` containers, produce 38 types. Every builder emits a Datadog-inspired
`data` payload the FE renders keyed on `type`.

| Family | `type` | Payload highlights |
|--------|--------|--------------------|
| graphs | `timeseries` | `series: [{label, labels, points: [[epoch_seconds, value]]}]` |
|        | `bar_chart` | `bars: [{label, value}]` |
|        | `pie_chart` | `slices: [{label, value, percent}], total` |
|        | `query_value` | `value, unit?, precision?` |
|        | `change` | `current, previous, delta_absolute, delta_ratio` |
|        | `distribution` | `buckets: [{le, count}]` |
|        | `heatmap` | same shape as `timeseries` (FE draws bands) |
|        | `scatter_plot` | `points: [{x, y, group?}]` |
|        | `sparkline` | `series: [{label, values, min, max, last}]` |
|        | `gauge` | `value, min, max, ratio, unit?` |
|        | `progress_bar` | `current, target, ratio, unit?` |
| lists  | `table` | `columns, rows, total_rows` |
|        | `top_list` | `columns, rows, ranked_by, order, total_rows` |
|        | `list_stream` | `items, total_rows` newest-first |
|        | `event_stream` | severity-tagged `items + counts_by_severity` |
| flows  | `funnel` | `stages: [{label, value, conversion_ratio}]` |
|        | `sankey` | `nodes, links: [{source, target, value}]` |
|        | `treemap` | `tiles: [{label, value, group?}]` sorted desc |
|        | `retention` | cohort grid `{periods, rows: [{cohort, values}]}` |
| reliability | `slo_summary` | `objective, attainment, target, error_budget, ...` |
|             | `alert_status` | `active, counts_by_severity, total` |
|             | `check_status` | `checks, summary: {ok, warn, fail, unknown}` |
|             | `service_summary` | `service, red: {rps, err, p50, p99}, health` |
|             | `flame_graph` | `roots: [{name, value, children}]` |
| architecture | `hostmap` | `tiles: [{host, value, group?}]` |
|              | `topology_map` | `nodes, edges: [{source, target, value?}]` |
|              | `geomap` | `points, areas` (mixed projections) |
| cost   | `cost_summary` | `currency, total, rows: [{group, amount}]` |
|        | `budget_summary` | `budget, actual, variance, utilization` |
| workflow | `process_steps` | ordered `steps`, completed/total, progress ratio, truncation evidence |
|          | `comparison` | field-level `before`, `after`, `changed`, changed/total counts |
| annotations | `free_text` | `body` (markdown) |
|             | `note` | `body, severity (info|warning|critical|ok)` |
|             | `image` | `src, alt, caption?`; rejects non-https / non-raster |
|             | `iframe` | `src, height?, sandbox?`; https-only |
| composite | `group` | recursive children; engine-special-cased |
|           | `tabs` | recursive children; engine-special-cased |
|           | `split_graph` | `panels` fanned out from `DataSet.series` |

The generic renderer uses bounded fallbacks where a specialized SDK would add
unnecessary runtime code: `geomap` renders coordinate and region tables without
a remote map script, Sankey renders an auditable weighted edge list, and flame
graphs cap depth and frame count. Raster `image` sources are revalidated in the
browser; SVG, credentialed URLs, and non-HTTPS schemes are rejected. `iframe`
remains a backend builder for non-workflow consumers but is never rendered by
the generated WorkflowApp surface.

A fork adds a new backend type by implementing `WidgetBuilder` and calling
`WidgetRegistry.register` at composition time. `GET /reports/registry` lets
the SPA report whether that type has a local renderer. Reports built from
already-supported types need no FE change; a new visualization shape needs a
small renderer before the SPA can present it.

## Datasource catalog

The available datasource adapters wrap existing seams or explicit local sources. Default
composition registers `audit`, `report_feed`, `security_assessment`, `metric`, `log_query`, and
`ontology`, using same-name `noop` bindings when providers are absent. `static`, `callable`, and
`filesystem_manifest` are available for tests or explicit fork registration.

| Name | Wraps | Sample projections |
|------|-------|--------------------|
| `audit` | duck-typed `AuditReader` (matches `ConsoleReadModel`) | `rows`, `count_by_action_kind`, `count_by_mode`, `count_by_actor`, `count_by_correlation`, `series_hourly`, `series_daily`, `count_total` |
| `report_feed` | `core.report_feed.ReportFeed` | `rows`, `count_by_severity`, `count_by_category`, `count_by_kind`, `count_by_resource`, `latest_per_resource`, `count_total` |
| `security_assessment` | security-category `ReportFeed` signals -> deterministic `SecurityAssessment` | `summary_value`, severity/category/resource counts, control status/rows, recommendations, CVEs, sources, positive controls, gaps, resources, compliance, evidence |
| `metric` | `shared.providers.metric.MetricProvider` | `series` (with `group_by`), `scalar_sum`, `percentiles` |
| `log_query` | `shared.providers.log_query.LogQueryProvider` | `rows`, `count_by_severity`, `pattern_group`, `series_hourly`, `count_total` |
| `ontology` | `OntologyInstanceStore` + `ProcessRuntimeStore` | ontology object/link/process projections |
| `static` / `noop` | in-memory | fixed / empty result; test seed |
| `callable` | any sync/async `(spec, since, until, variables) -> DataSet` fn | as declared by the callable |
| `filesystem_manifest` | filesystem `Path` | `rows`, `count_total`; refuses `..` traversal |

Every datasource is **read-only, async**. `core/` never imports
`delivery/`; the `audit` adapter takes a narrow duck-typed Protocol so
the wire-up stays one-way.

The `ontology` datasource MUST project every ObjectType property through its declared
`access_scope` and `purpose_binding` before a widget sees it. The composition root supplies the
trusted ObjectType registry and projection request; the default is `reader` with no declared
purpose, so missing caller context fails closed. Report YAML, query parameters, and report
variables cannot raise that role or add a purpose. Redacted values use the shared placeholder and
carry bounded `__redactions__` metadata; raw object keys are not emitted through topology edges
when the key property itself is redacted.

A fork adds a new source (Cost Management, cluster inventory, custom
Postgres view) by implementing `ReportDataSource` and calling
`DataSourceRegistry.register`.

### Security Assessment report

`rule-catalog/reports/security-assessment.yaml` exposes a read-only deep
assessment at `/reports/security-assessment`. Its datasource converts
`SignalKind.SECURITY_ASSESSMENT` records into normalized control observations
and converts other security-category signals into findings. One render-window
assessment is cached inside the datasource so its 20 or more widgets query the
underlying feed once, not once per widget. The cache has a five-second TTL so an
identical report window cannot retain stale data indefinitely. Within the report
window, only the newest observation for each `(control_id, resource_ref)` pair
contributes to current posture; older observations remain in the durable feed for
history but do not double-count the current assessment.

Source freshness is derived against a configurable freshness TTL. Provider
errors are reduced to a bounded exception class before they reach the report;
raw provider response text is never rendered.

The page includes executive verdict and completeness metrics,
pass/evidence/source coverage, control status, severity/category/resource
distributions, and tabbed tables for configuration and patch controls,
prioritized remediation, CVE applicability, data-source coverage, verified
positive controls, unknowns and evidence gaps, resource rollups, compliance
mappings, and evidence citations. An unavailable source is rendered as a gap
and lowers completeness; it never becomes an implicit passing control.

#### Service Health detection

With `FDAI_SERVICE_HEALTH_SIGNALS_ENABLED=1`, Core records `service_health` report signals from the
Service Health reads that the observation campaign already makes. The switch is off by default
(Terraform `service_health_signals_enabled`), adds no Azure reader or polling loop, and grants no
execution authority. While it is off, Core neither queries nor writes `report_signal` for this.

- **Events**: only active events that have started are recorded. `SecurityAdvisory` becomes a
  `security` signal; `ServiceIssue`, `HealthAdvisory`, and `PlannedMaintenance` become `workload`
  signals. Provider prose appears only in the title.
- **Severity**: the provider level decides. An unrecognized level falls back to the more severe
  per-type default, and a security advisory or outage never drops below `medium`.
- **Scope and repetition**: a signal names a `scope-<digest>`, never a subscription id. Its id
  includes the scope and the UTC day, so an active event is re-affirmed once a day.
- **Incomplete reads**: a failed, truncated, or partly unparseable read marks the recorded events
  `collection_complete=false`. With no recorded event, it writes one `service-health.source_gap`
  signal per scope, reason, and day, so an empty feed is never read as a clear subscription.
- **Unreviewed types**: an active event of another type, such as `Billing`, gets no event signal. It
  counts as an incomplete collection with the reason `unreviewed_event_type`.
- **Write failure**: the `service-health` source is marked degraded with a bounded reason that never
  carries a server message. Alert handling is not affected.

Resolution isn't tracked in the report feed: an event that leaves the active set stops producing
signals and ages out of the report window. No Operator report reads these signals yet, because the
Operator role can't read `report_signal` and its only view is limited to chaos results. No live
Azure receipt exists for this path.

## Format catalog

| Name | Content-Type | Notes |
|------|--------------|-------|
| `json` | `application/json` | Canonical FE contract; UTF-8, compact |
| `markdown` | `text/markdown; charset=utf-8` | Notebook-style; HTML-escapes row cells |
| `csv` | `text/csv; charset=utf-8` | Formula-injection safe; flattens tables |
| `html` | `text/html; charset=utf-8` | Standalone `<article>` fragment |
| `text` | `text/plain; charset=utf-8` | Stdout-friendly summary |
| `ndjson` | `application/x-ndjson` | Header line + one line per widget |
| `xlsx` **(WARA file sink)** | `application/vnd.openxmlformats-officedocument.spreadsheetml.sheet` | Text-only cells; complete metadata and widget error sheets |
| `pptx` **(WARA file sink)** | `application/vnd.openxmlformats-officedocument.presentationml.presentation` | Paginated complete content, including errors and unknowns |
| `prometheus` **(opt-in)** | `text/plain; version=0.0.4` | Scalar / timeseries widgets only; NOT registered by default |
| `pdf` **(target opt-in)** | `application/pdf` | Independent Operator Service adapter; advertised only when the `pdf-report` extra is installed and registered |

A fork adds further formats by implementing `FormatEncoder`
and calling `FormatRegistry.register`.

The scheduled WARA file sink registers delivery-owned Office encoders with the same `RenderedReport`
as JSON and CSV. Core default formats remain unchanged. Oversized Excel cells fail explicitly instead
of being shortened. Independent Operator targets register their own supported HTTP formats.

The reviewed target adapter lives at
`services_rs/operator-service/src/reporting/pdf_format.py`, outside
`core/` and without importing another service implementation. The Operator route reads the same
materialized report envelope used by JSON presentation, then the adapter only arranges those
recorded values. It escapes every value, binds the canonical source-envelope digest, preserves
unavailable and errored sections, and performs no new RCA or recommendation analysis. Composition
advertises `pdf` only when the `pdf-report` package extra imports and the encoder is registered;
otherwise an explicit `format=pdf` request fails before projection access. Focused pagination,
rendering, digest, unavailable-section, and no-analysis checks are required before registration.

Optional recorded audit fields (`rca_impact`, `rca_contributing_factors`,
`rca_alternative_hypotheses`, `rca_recovery_validation`, `rca_control_gaps`,
`rca_recommendations`, and `rca_limitations`) populate the analytical chapters.
Each field is a bounded list of mappings projected by
`core/reporting/datasources/audit_rca.py`. Any future PDF layer may only arrange
these server-owned facts and must perform no analysis of its own.

## FE JSON contract

`GET /reports/{id}/render` returns:

```json
{
  "id": "shadow-mode-daily",
  "version": "1.0.0",
  "name": "Shadow-Mode Daily Rollup",
  "description": "...",
  "generated_at": "2026-07-10T12:00:00+00:00",
  "provenance": {
    "availability": "available",
    "synthetic": false,
    "sources": [
      {
        "datasource": "audit",
        "source": "audit",
        "availability": "available",
        "synthetic": false,
        "as_of": "2026-07-10T11:59:30+00:00"
      }
    ]
  },
  "time_range": {
    "since": "2026-07-09T12:00:00+00:00",
    "until": "2026-07-10T12:00:00+00:00"
  },
  "variables": {"env": "prod"},
  "widgets": [
    {
      "id": "total-shadow",
      "type": "query_value",
      "title": "Shadow-mode entries (24h)",
      "data": {"value": 1200, "unit": "entries"},
      "options": {"unit": "entries"}
    },
    {
      "id": "broken",
      "type": "table",
      "title": "Broken",
      "data": {},
      "options": {},
      "error": "datasource error: RuntimeError: boom"
    }
  ],
  "tags": ["control-loop", "shadow-mode"]
}
```

`generated_at` is the report render time, not the evidence observation time.
`provenance.sources[].as_of` carries evidence freshness when the composition
root can provide it. Datasource registrations default to `unknown`; explicit
Noop bindings report `availability=unavailable`, composition can report
`availability=partial` when only part of a source is authoritative, and local
static sources report `synthetic=true`. The console labels these states and
never presents a fresh render time as fresh evidence. Annotation-only reports use
`availability=not_applicable`.

Catalog summaries include the recursive datasource ids declared by each
report. When no report id is explicit in the URL, the console excludes reports
whose datasources are explicitly unavailable before choosing a render-ready
default. Unknown legacy descriptors remain eligible, and an explicit report id
is always preserved so unavailable evidence stays inspectable rather than
being silently replaced.

The FE only needs to know `type` and the per-type `data` schema in
[Widget catalog](#widget-catalog). New reports and new datasources do
not change this envelope.

## YAML report definition

Full schema: [`rule-catalog/reports/schema/report.schema.json`](../../../rule-catalog/reports/schema/report.schema.json).

```yaml
id: shadow-mode-daily
version: 1.0.0
name: Shadow-Mode Daily Rollup
description: |
  Yesterday's shadow-mode activity.
tags:
  - control-loop
  - shadow-mode
time_range:
  last: 1d          # alias for relative_duration; also since/until pair
variables:
  - name: env
    default: prod
    values: [prod, staging]
widgets:
  - id: total-shadow
    type: query_value
    title: Shadow-mode entries (24h)
    query:
      datasource: audit
      parameters:
        projection: count_total
    options:
      unit: entries
  - id: by-mode
    type: bar_chart
    title: Enforce vs shadow
    query:
      datasource: audit
      parameters:
        projection: count_by_mode
```

Loader ([`core.reporting.catalog.load_report_catalog`](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/crates/core/fdai-domain-core/src/migrated/reporting/catalog.rs)):

- validates every file against the JSON Schema
  (`additionalProperties: false` at every level - a typo fails at
  load time, not at first render);
- with `allowed_widget_types` / `allowed_datasources` (the composition
  helper passes them), a YAML that references an unwired name is a
  load-time error;
- rejects duplicate report ids across files;
- rejects multi-document YAML.

Six reports ship in the current catalog:

- [`shadow-mode-daily.yaml`](../../../rule-catalog/reports/shadow-mode-daily.yaml) - audit KPI + top lists.
- [`signal-feed-overview.yaml`](../../../rule-catalog/reports/signal-feed-overview.yaml) - report-feed rollup with a `category` variable.
- [`metric-explorer.yaml`](../../../rule-catalog/reports/metric-explorer.yaml) - generic parameterized metric explorer.
- [`architecture-review-process.yaml`](../../../rule-catalog/reports/architecture-review-process.yaml) - architecture review process evidence.
- [`incident-rca-dossier.yaml`](../../../rule-catalog/reports/incident-rca-dossier.yaml) - correlation-scoped RCA dossier.
- [`security-assessment.yaml`](../../../rule-catalog/reports/security-assessment.yaml) - security control assessment.

## Operator API routes

Eight GETs, mounted under a configurable prefix (default `/reports`) by
[`build_reporting_routes`](../../../services_rs/operator-service/src/):

| Route | Purpose |
|-------|---------|
| `GET /reports` | List every report (id, name, description, version, tags, widget count, declared variables) |
| `GET /reports/registry` | Wired datasource / widget-type / format names |
| `GET /reports/formats` | Encoder catalog with `name` + `content_type` |
| `GET /reports/widget-types` | Registered widget type names |
| `GET /reports/datasources` | Registered datasource names |
| `GET /reports/health` | Engine diagnostic snapshot (counts + config) |
| `GET /reports/{id}` | Full report definition (projection of the loaded `ReportSpec`) |
| `GET /reports/{id}/render?format=json\|markdown\|csv\|html\|text\|ndjson\|pdf&<vars>` | The rendered payload; `pdf` is present only with the Operator `pdf-report` extra |

The routes plug into the existing Operator API through `OperatorApiConfig.reporting`:

```python
from fdai.core.reporting.composition import default_reporting_engine
from fdai.delivery.operator_api.routes.reporting import ReportingConfig
from fdai.delivery.operator_api.main import OperatorApiConfig, build_app

engine, formats = default_reporting_engine(
    reports_root=Path("rule-catalog/reports"),
    audit_reader=console_read_model,
    report_feed=my_feed,
    metric_provider=container.metric_provider,
    log_query_provider=container.log_query_provider,
)
config = OperatorApiConfig(
    dev_mode=False,
    reporting=ReportingConfig(engine=engine, formats=formats),
)
app = build_app(authenticator=..., read_model=console_read_model, config=config)
```

Every route:

- hits the shared reader-role gate;
- validates the format name and (via the engine) the variable overrides
  before any datasource query;
- returns 404 on unknown report, 400 on unknown format / variable, 405
  on any non-GET method (Starlette default).

## Fork extension recipes

### 1. Add a report

Drop a YAML under `rule-catalog/reports/` (or a fork-local directory
your composition root also loads). No Python change.

### 2. Add a datasource

```python
class CostManagementDataSource:
    name = "cost_management"

    async def query(self, spec, *, since, until, variables):
        ...
        return DataSet(rows=(...), columns=(...))

engine.datasource_registry().register(CostManagementDataSource(...))
```

Any report YAML with `query.datasource: cost_management` now renders.

### 3. Add a widget type

```python
class KpiTileBuilder:
    type_name = "kpi_tile"

    def build(self, *, spec, data):
        return {"value": data.scalar, "delta": spec.options.get("delta")}

engine.widget_registry().register(KpiTileBuilder())
```

Any YAML using `type: kpi_tile` now renders; `GET /reports/registry`
advertises the new type.

### 4. Add a format encoder

```python
class PdfFormatEncoder:
    name = "pdf"
    content_type = "application/pdf"

    def encode(self, report):
        return _render_pdf(report.to_dict())

formats.register(PdfFormatEncoder())
```

After that encoder is registered, `GET /reports/{id}/render?format=pdf` can work.

### 5. Change the route prefix

Set `ReportingConfig(prefix="/dashboards")` at composition time. The
factory validates the prefix does not collide with a core or panel
route.

## Safety and invariants

- **Read-only**. No POST / PUT / DELETE / PATCH route exists on this
  surface; there is no widget type that mutates state
  ([app-shape.instructions.md § Anti-Patterns](../../../.github/instructions/app-shape.instructions.md#anti-patterns-avoid)).
- **Fail-closed at boundaries**. Variable overrides not declared or
  outside the allowlist are rejected before any datasource is
  touched. YAML with an unknown widget type or an unwired datasource
  is rejected at catalog-load time.
- **Per-widget error isolation**. A broken source never fails the whole
  report; the offending widget is rendered with `error` set. Mirrors
  the `ReportFeed` pattern.
- **Explicit I/O boundaries**. Default provider-backed datasources wrap approved seams
  (`AuditReader`, `MetricProvider`, `LogQueryProvider`, `ReportFeed`, ontology/process stores).
  Local `filesystem_manifest` and `callable` adapters are opt-in, bounded, read-only registrations.
  The migration ownership manifest also registers Core-owned tables such as
  `licensing_entitlement_state` that no shipped datasource wraps, so no shipped report reads them.
- **`core/` never imports `delivery/`**. The audit adapter takes a
  narrow duck-typed Protocol so the composition wire-up stays one-way
  (guarded until 2026-12-08 by [`scripts/quality/architecture/check-core-imports.sh`](https://github.com/dotnetpower/fdai/blob/68d2b06b9568f35a92428a00fd1daf81e3261053/scripts/quality/architecture/check-core-imports.sh),
  which was removed in the Rust cutover).
- **ASCII-only markdown / audit surfaces**. The markdown encoder ships
  no smart quotes / em-dash / NBSP; enforced by
  [`scripts/quality/repository/check-punctuation.sh`](https://github.com/dotnetpower/fdai/blob/68d2b06b9568f35a92428a00fd1daf81e3261053/_archive/python/scripts/quality/repository/check-punctuation.sh).

### Hardening (batch-5 critique-driven pass)

Ten safeguards were added after a systematic OWASP + `app-shape`
critique of the shipped subsystem. Each is covered by a dedicated test
in [`services/core-control-plane/tests/core/reporting/`](https://github.com/dotnetpower/fdai/tree/68d2b06b9568f35a92428a00fd1daf81e3261053/_archive/python/services/core-control-plane/tests/core/reporting):

1. **CSV formula injection** - cells starting with `=` / `+` / `-` /
   `@` / TAB / CR are prefixed with `'` (OWASP CSV injection).
2. **Markdown HTML escape** - row cells escape `&` / `<` / `>` / `|`
   so a permissive markdown viewer never renders inline HTML.
3. **Image extension allowlist** - `png` / `jpg` / `jpeg` / `gif` /
   `webp` / `avif` only; `svg` is refused because it can carry
   script content.
4. **Per-widget timeout** - `ReportEngineConfig.per_widget_timeout_seconds`
   wraps each datasource call in `asyncio.wait_for`; a hang becomes an
   `error` widget instead of a request hang.
5. **`$var` / `${var}` substitution** in `QuerySpec.parameters` via
   the pure `substitute` helper. Undeclared references raise
   `VariableRejectedError` before the datasource is touched.
6. **Catalog loader size guards** - `max_file_size_bytes` /
   `max_files` / `max_widgets_per_report` cap memory exposure to a
   hostile YAML tree; violations fail at load, not at first render.
7. **Report id / format regex validation** at the Operator API edge so a
   `../../etc/passwd` probe never reaches the catalog lookup.
8. **Rendered error length cap** - `ReportEngineConfig.max_error_message_chars`
   (default 512) truncates long tracebacks with a `...truncated` marker.
9. **Audit datasource tz-aware datetime comparison** - `since` /
   `until` are UTC-coerced (tz-naive input treated as UTC) so a naive
   filter cannot silently exclude legitimate rows.
10. **Rendered widget-count cap** - `ReportEngineConfig.max_widgets_per_report`
    (default 200) replaces oversize renders with a single sentinel
    widget instead of blowing up the response.

### Hardening (batch-6 widget-builder pass)

A second critique targeted the expanded widget-builder catalog: builders
transform untrusted datasource values, so a hostile or buggy value must
never crash serialization or misorder a chart. Each item is covered in
[`services/core-control-plane/tests/core/reporting/test_widgets_hardening.py`](https://github.com/dotnetpower/fdai/blob/68d2b06b9568f35a92428a00fd1daf81e3261053/_archive/python/services/core-control-plane/tests/core/reporting/test_widgets_hardening.py):

1. **JSON non-finite safety** - `JsonFormatEncoder` recursively rewrites
   `NaN` / `+-Inf` to `null` and sets `allow_nan=False`, so a datasource
   value can never emit a body strict JSON parsers reject (RFC 8259 has
   no `NaN` / `Infinity` token).
2. **Flame-graph cycle prevention** - cyclic / self-parent rows are
   dropped so the emitted structure is always a forest; a cycle would
   otherwise raise `ValueError: Circular reference` at `json.dumps` time,
   *outside* the per-widget isolation, failing the whole report.
3. **Graph numeric coercion** - `graphs._as_number` rejects non-finite
   floats, so gauge / progress / pie / scatter / change never emit `NaN`.
4. **Cost numeric coercion** - `cost._numeric` rejects non-finite (incl.
   `"nan"` / `"inf"` strings) so a cost total is always finite.
5. **Flow numeric coercion** - `flows._numeric_or_none` rejects
   non-finite so funnel ratios / treemap sort stay well-defined.
6. **List sort-key safety** - `lists._numeric` maps non-finite to `-inf`
   so a `NaN` rank cannot scramble `top_list` ordering.
7. **Sparkline finite-safe summary** - `min` / `max` / `last` are
   computed from finite points only; a `None` / non-numeric point no
   longer raises `TypeError`.
8. **Stream timestamp ordering** - `list_stream` / `event_stream` use a
   numeric-aware sort key so epoch-integer timestamps order correctly
   (a `str()` sort put `9` after `100`).
9. **Pie magnitude percent** - slice percentages derive from the sum of
   magnitudes, so a negative or mixed-sign dataset cannot produce a
   percent `> 1` or a divide-by-signed-total artifact.
10. **`__all__` placement** - the late-defined `EventStreamBuilder` /
    `RetentionBuilder` are exported after their class definitions, not
    before, so `import *` and static analysis stay consistent.

## Implementation status

### Implementation scope

| Area | State | Evidence | Notes |
|------|-------|----------|-------|
| WARA delivery Office encoders and complete file exports | implemented | `delivery/wara_office_formats.py`; `core/wara/report.py`; `delivery/wara_report.py`; focused Office/export cohort 16 passed | The MIT-licensed openpyxl and python-pptx dependencies produce real XLSX/PPTX without Office automation. All 393 WARA results, metadata, errors and unavailable sources are preserved within explicit budgets. Core default formats and independent Operator HTTP format registration are unchanged. |
| Private intent storage/report-source separation | not-applicable | #2268; Core intent table ownership and the paired source-boundary note above | No report datasource, widget, format, route, or operational result is registered by private intent persistence. Future report consumption needs explicit source integration and current admission. |
| Core contracts, registries, engine, widgets, and default formats | implemented | `services/core-control-plane/src/fdai/core/reporting/`; `services/core-control-plane/tests/core/reporting/` | Focused tests cover catalog loading, bounds, substitution, per-widget isolation, datasource contracts, widgets, formats, and hardening safeguards. |
| Declarative report catalog and schema | implemented | `rule-catalog/reports/`; `rule-catalog/reports/schema/report.schema.json`; reporting catalog tests | Reviewed YAML reports and capability metadata load through the bounded schema. |
| Operator API read routes and Console Reports view | validated | `fdai_operator_service/reporting/incident_rca_projection.py`; `docs/baselines/incident-rca-report-assurance-2026-08-15.json`; focused Operator and Console tests | Authenticated GET-only inventory, registry, audit-backed Incident RCA rendering, and Console presentation passed without mutation authority. |
| Operator route-family composition boundary | implemented | `fdai_operator_service/composition_routes.py`; focused Operator route-count and family tests | The current route-family count includes service-owned routes outside reporting. Those routes do not create reporting widgets, datasources, report formats, or write authority. |
| Measured chaos enforce results | implemented | `fdai/delivery/chaos/enforce_report.py`; `fdai_operator_service/reporting/chaos_results_projection.py`; `20260921_operator_chaos_report_read.py`; focused importer, projection, and migration tests | Strict imports retain observational `report_signal` records and the Operator role reads only a filtered security-barrier view. No control-loop authority record is manufactured. |
| Azure Service Health report signals | implemented | `services_rs/core-control-plane/src/service_health_report_signals.rs` and its tests | Opt-in and off by default. Stored signals have no Operator report reader, and no live Azure receipt exists. |
| Authoritative datasource bindings and operational freshness | in-progress | Reporting datasource adapters and provenance envelope; `test_models.py` | Adapters and explicit available, partial, unavailable, and unknown source states exist, but each deployment must bind authoritative providers and retain freshness, unavailable, timeout, and partial-widget evidence. |
| Optional PDF format and RCA dossier delivery | validated | `fdai_operator_service/reporting/pdf_format.py`; Operator operations routes; `console/src/routes/reports.tsx`; `docs/baselines/incident-rca-report-assurance-2026-08-15.json`; focused Operator and Console tests | Authenticated Browser Entra verified catalog and registry agreement, the redacted envelope, and a 38809-byte PDF while preserving gaps and adding no analysis. |

### Implementation history

| Date | State | Change | Evidence | Remaining |
|------|-------|--------|----------|-----------|
| 2026-11-01 | implemented | Added `/scheduler-runs` to `REFERENCE_PANEL_ROUTES` (`composition_routes.py`) as an `operations-panel` route outside the reporting registries without adding a report datasource, widget, or format. | `current change`; `test_operator_service_full_composition.py` (`7 passed`). | Authoritative datasource and freshness receipts remain tracked below. |
| 2026-10-30 | implemented | Added bounded delivery-owned XLSX/PPTX encoders and the private WARA sink over the same read-only report as JSON/CSV. | `current change`; Office round trips, formula safety, cell/8 MiB/1,000-slide ceilings, 393-row exports and file permissions passed in the 16-test focused cohort; strict mypy and Ruff passed. | Register an independent target adapter and retain its authenticated HTTP evidence before advertising Office formats from that target. |
| 2026-10-21 | not-applicable | Distinguished Core-private installation-entitlement acceptance storage from report datasources and Operator access. No report surface changes. | Current paired owning note; #2352; licensing source commit `4975461319283d8a2d82565f6bf775eaf6fd484b`; 443 focused licensing/PG/runtime/CLI tests and 74 migration inventory checks passed. | Existing reporting exits remain unchanged; local acceptance supplies no operational result. |
| 2026-10-19 | not-applicable | Documented the three Core-owned private intent/provenance tables as non-report storage, without changing report registries or output qualification. | Current documentation change; #2268; paired source-boundary note and scoped route/translation/ledger checks. | Existing reporting datasource and freshness gates remain; private SDK persistence/readback is not report availability or operational-outcome evidence. |
| 2026-09-28 | implemented | Registered the five Core-owned insert-only operational evidence proof tables in the shared service-migration inventory without adding them to reporting sources, widgets, routes, or write authority. | `current change`; `tests/integration/services/test_service_migration_inventory.py` passed 73 cases, and the loopback PostgreSQL role test proved only the verifier role inserts proof records. | No reporting behavior or datasource evidence changed. |
| 2026-09-22 | implemented | Registered the Core-owned Rule activation receipt table in the shared service-migration inventory without adding it to reporting sources, widgets, routes, or write authority. | `current change`; service migration inventory passed 73 cases and the real PostgreSQL role test proved Operator has no direct receipt-table access. | No reporting behavior or datasource evidence changed. |
| 2026-08-14 | in-progress | Adopted the implementation ledger and corrected the optional PDF implementation claim; earlier provenance was not reconstructed. | `current change`; current reporting core, catalog, Operator, Console, and focused checks listed in the scope table. | Retain authoritative datasource evidence and implement optional PDF delivery before advertising it. |
| 2026-08-14 | implemented | Added opt-in PDF delivery to the independent Operator Service and exposed the Console download control only when catalog and runtime registry agree. | `current change`; service-local encoder, operations route negotiation, package extra, Console control, and focused PDF, route, composition, and Console tests. | Retain authenticated inventory, render, unavailable, error-isolation, and read-only runtime receipts. |
| 2026-08-14 | implemented | Bound the built-in Incident RCA dossier to the authoritative Operator audit reader instead of requiring an unmaterialized generic operations row. | `current change`; `incident_rca_projection.py`, composition binding, 3 focused reader tests, and 65 Operator family/composition tests. | Retain the authenticated roster-to-RCA-to-report/PDF receipt. |
| 2026-08-15 | validated | Retained authenticated inventory, registry, audit-backed render, Console, PDF, and no-RCA unavailable evidence for the built-in Incident dossier. | `current change`; `docs/baselines/incident-rca-report-assurance-2026-08-15.json`; source `014974045e70e35c26e489fa238345cf70bc3ca3` has a central receipt. | Broader production datasource campaigns remain open below. |
| 2026-08-15 | implemented | Added the `check-report-format-boundary` gate so a format module must contribute exactly one `FormatEncoder`, be exported and registered or documented as opt-in, and import nothing outside `core/reporting` and shared contracts. | `current change`; `scripts/quality/architecture/check-report-format-boundary.py`; `pytest tests/integration/scripts/test_report_format_boundary.py` (5 passed); pre-commit, `verify.sh`, and CI wiring. | Production datasource and authenticated surface receipts remain open. |
| 2026-10-15 | implemented | Aligned Core datasource provenance with the Console contract so a composition root can retain an explicit partial-source state instead of collapsing it to unknown or unavailable. | `current change`; `services/core-control-plane/src/fdai/core/reporting/models.py`; focused reporting model tests (`9 passed`). | Retain deployment-specific freshness, timeout, partial-source, and authenticated surface receipts. |
| 2026-09-21 | implemented | Added strict chaos enforce-report import, SELECT-only Operator projection, and a measured Console report with bounded windows. | `current change`; importer, report-feed, Operator projection, and migration paths; focused pytest, Ruff, and strict mypy checks. | Retain a governed production render receipt under the datasource evidence item below. |
| 2026-09-28 | implemented | The legacy reference-sweep driver that produced chaos enforce reports now refuses every live run until it is ported onto the governed chaos adapter. The importer, Operator projection, and Console report are unchanged, but no new measured results arrive meanwhile. | `current change` in `scripts/catalog/run-enforce-scenarios.py` and `tests/integration/infra/test_scenario_lab.py`; focused scenario-lab contract tests passed. | Resume measured chaos results only from a governed run after the sweep is ported onto `GovernedChaosExecutionAdapter` ([#94](https://github.com/dotnetpower/fdai/issues/94)). |
| 2026-09-28 | implemented | Restored the measured-result source on the governed path. `scripts/catalog/run-catalog-scenario.py` now writes `enforce-report.json` in the same importable contract the report feed reads, produced by `enforce_report_record` in the module that validates it, and the retired raw sweep driver was removed. Only a run that produced an experiment contributes a record, so a refused, replayed, or errored run adds nothing. The importer, Operator projection, and Console report are unchanged. | `current change` in `services/core-control-plane/src/fdai/delivery/chaos/enforce_report.py`, `services/core-control-plane/src/fdai/delivery/chaos/governed_outcome.py`, `scripts/catalog/run-catalog-scenario.py`, and the linked tests; focused enforce-report, report-feed, catalog-runner, and scenario-lab tests passed, including measured-report presence and absence. | Retain a measured report from an approved live governed run; no governed live run, promotion, or Azure operation was performed. |
| 2026-09-28 | implemented | Pinned the measured report where a deployment's evidence projection reads it. `run-catalog-scenario.py --measured-report <path>` writes the same importable record to an exact path, and the scenario-lab sweep supplies `$FDAI_ENFORCE_REPORT_ROOT/report.json`, the path its protected workflow already projects and then shreds. Only a measured run creates the file, so a refused sweep leaves the projection with nothing to claim instead of an empty success. | `current change` in `scripts/catalog/run-catalog-scenario.py`, `scripts/deployment/scenario-lab/run-reference-sweep.sh`, and the linked tests; focused catalog-runner and scenario-lab tests passed, including pinned-report presence, refused-run absence, and the workflow's projection and outcome-gate contract. | An `all` sweep cannot yet satisfy the workflow's ten-run outcome gate while `db`, `llm_endpoint`, and `lb` targets lack a canonical identity; no governed live run or Azure operation was performed. |
| 2026-09-28 | implemented | Widened the set of scenarios that can produce a measured result. The catalog runner now binds the optional MySQL and model substrate the scenario lab already publishes, and the approved target is derived from the injector reference, so the database, model-endpoint, replica-scale and rollout scenarios reach the adapter instead of refusing with `refused_target_type` and contributing nothing. The report schema, importer, Operator projection and Console report are unchanged. | `current change` in `scripts/catalog/run-catalog-scenario.py`, `services/core-control-plane/src/fdai/delivery/chaos/substrate_bindings.py`, `services/core-control-plane/src/fdai/delivery/chaos/mutation_scope.py`; focused chaos, mutation-scope, substrate-binding, catalog-runner and scenario-lab suites passed 487 tests. | A measured report still requires an approved live governed run; none was performed. |
| 2026-12-25 | implemented | Restored the opt-in Azure Service Health report signals in the Rust Core over the existing observation campaign reads, and added `security_advisory` to the reviewed event types, the report signal kinds, and the inventory query vocabulary. | `current change`; `service_health_report_signals.rs`; focused Core and `fdai-domain-core` tests and the PostgreSQL tests on a disposable server passed. | Retain a live deployed receipt and add an Operator reader; none is claimed. |

### Remaining work

- [ ] Retain a deployed Service Health signal receipt (`FDAI_SERVICE_HEALTH_SIGNALS_ENABLED=1`) showing event signals, daily re-affirmation, and the `source_gap` posture, and add an Operator report reader for `service_health` signals (issue 3003).
- [ ] Resume measured chaos enforce results from governed runs. The sweep is ported and writes the
  importable report, so what remains is a run that produces one: a deployment must install the
  `fdai.governed_chaos` provider and a scenario must be promoted, or every run refuses before
  substrate access. Both are tracked as remaining work in
  [recovery-and-chaos-enforcement](../../roadmap-implementation/decisioning/recovery-and-chaos-enforcement.md#remaining-work).
- [ ] Retain governed render receipts for each production datasource showing source identity, cutoff, freshness, unavailable and timeout behavior, partial-widget isolation, and no synthetic-to-live substitution.
- [ ] Retain authenticated Operator API and Console receipts for report inventory, explicit unavailable report selection, variable rejection, unknown format, render error isolation, and read-only method enforcement.
- [x] Implement an optional PDF delivery module, registry binding, package extra, authenticated GET-only control, and focused escaping, digest, pagination, unavailable-section, no-analysis, and no-network tests before advertising `pdf`.
- [x] Downstream format additions stay behind `FormatEncoder` and composition registration: `scripts/quality/architecture/check-report-format-boundary.py` parses each format module and rejects one that does not contribute exactly one encoder, is not really imported or exported by the package, is neither registered in `defaults.py` nor listed as a reviewed opt-in, uses a relative import, or names a dependency outside `core/reporting` and the shared contracts. The package stays flat and the infrastructure modules may not define an encoder, so neither a subdirectory nor `defaults.py` itself can carry an unchecked one. It runs in pre-commit, `verify.sh`, and CI.

## Related

- [operator-console.md](operator-console.md) - the pull surface these
  reports render inside.
- [project-structure.md](../architecture/project-structure.md#customization-via-dependency-injection) -
  the DI seam catalog every fork wires against.
- [docs/internals/datadog-visualization-surface.md](../../internals/datadog-visualization-surface.md) -
  the industry-reference viz catalog this subsystem draws from.
