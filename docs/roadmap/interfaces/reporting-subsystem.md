---
title: Reporting Subsystem
---
# Reporting Subsystem

A design for reports that are declared in YAML and drawn by one generic renderer: a new report is a
YAML file, a new data source is one adapter, and a new visual shape needs a data builder and a
reviewed renderer.

> **Current state (checked 2026-12-30):** The declarative engine isn't built in the Rust version. No
> Rust code loads `rule-catalog/reports/*.yaml`, the four registries don't exist, and the Operator
> service answers `404` for every `/reports` path. What runs is a fixed set of reports in the Console;
> see [What the Console shows today](#what-the-console-shows-today). The
> [Service Health signals](#service-health-detection) also run. Everything else on this page is a
> design, even where it uses the present tense.

Reports are read-only by contract. A report never executes anything and never holds the executor
identity ([app-shape.instructions.md § Layer Boundaries](../../../.github/instructions/app-shape.instructions.md#layer-boundaries-security)).

A table doesn't become a report source because a service owns it. Licensing, workflow authoring,
document intent, authentication receipt, and conversation tables are private to their owners. A
report may read one only after an explicit data source adapter exists that checks access and says how
fresh the data is.

## Why it exists

Without a shared engine, every new board (cost, drift, recovery drill history) needs its own handler,
its own JSON shape, and its own renderer. The Console works that way today, and it doesn't scale.

The design turns "new report" into a YAML file plus, at most, a new data source. The front end is a
generic renderer keyed on the widget `type`, so it doesn't change when a report is added.

## Architecture

![Architecture. The main stages are rule-catalog/reports/*.yaml, ReportCatalog, ReportEngine, WidgetRegistry, DataSourceRegistry, RenderedReport, FormatRegistry, GET /reports/id/render, Console SPA.](../../diagrams/generated/fdai-roadmap-interfaces-reporting-subsystem-01.en.svg)

Four registries, one engine (none of these types exists in Rust yet):

- `ReportCatalog` - `id -> ReportSpec`, loaded from YAML.
- `DataSourceRegistry` - `name -> ReportDataSource` (asynchronous, read-only, does the I/O).
- `WidgetRegistry` - `type -> WidgetBuilder` (synchronous, CPU only, no side effects).
- `FormatRegistry` - `name -> FormatEncoder` (JSON, Markdown, CSV, and so on).

The engine walks a `ReportSpec` in order, hands each widget's `QuerySpec` to the named data source,
and passes the returned `DataSet` through the matching builder. **An error stays inside its widget**:
a broken source or builder renders that widget with `error` set and empty `data`, and every other
widget still renders.

### What the Console shows today

The Console serves its own reports page at `/evidence/reports`. The reports are written in Rust, not
in YAML:

| Present file | What it does |
|--------------|--------------|
| `console_rs/src/domains/evidence/part1_panel_ids.rs` | `GET /api/v1/evidence/reports` and `/api/v1/evidence/reports/detailed`. The handler asks the Operator service for `/reports` first. That path doesn't exist there, so the Console's own database reads answer. |
| `console_rs/src/repos/evidence/part3_browser_evidence.rs` | Builds the reports `security-posture-live`, `executive-brief-live`, `audit-governance-live`, and `retention-policy-live` from PostgreSQL. |
| `console_rs/src/domains/evidence/part2_evidence_reports_export_pdf.rs` and `part3_evidence_reports_export_xlsx.rs` | `GET /api/v1/evidence/reports/export.pdf` and `export.xlsx`. |
| `console_rs/src/repos/evidence/report_schedules.rs` | Daily, weekly, or monthly report mail with the PDF or Excel file attached. A report without measured data isn't sent. |
| `console_rs/src/operations_report.rs` and `console_rs/src/domains/evidence/operations_report_api.rs` | The operations and security report `operations-security-live`: a preview, and the same facts as Excel, PDF, and PowerPoint. |
| `crates/adapters/fdai-report-studio` | Turns the investigation of Core into one set of facts and writes the three files from it. |

**Operations and security report.** Core answers with the investigation; the Console never writes its
own findings. The report follows these rules:

- **Same numbers:** all three files come from one set of facts. The Console reads the finished files
  again and releases none when a number or an ID differs.
- **Empty stays visible:** a part without data is listed with the reason, never as zero.
- **Entries:** a Contributor or higher sets the owner and the due date of an action, or reports it as
  done. It counts as done only when a record in Azure proves it.
- **Hidden names:** an edition for sharing replaces accounts, resources, subscriptions, and addresses
  with numbers. No file is released while a hidden name is still readable in it.
- **Nothing stored:** finished files stay in memory for 20 minutes, only for the person who made them.
- **By mail:** a schedule can attach the three files. The scheduler has no signed-in person, so the
  Console uses the random `FDAI_OPERATOR_CONTROL_TOKEN` that every installation already keeps in its
  Key Vault and reads through managed identity. For a request without a person, Core accepts it only
  for reading the cases, and only when the request also carries the header `x-fdai-purpose:
  scheduled-report`. Forwarders of the Console attach the token but never this header. The records of a
  case and every entry still need a person. When Core refuses, the mail is recorded as skipped with the
  reason.
- **Recipients outside:** the form suggests hidden names when a recipient uses another mail domain than
  the signed-in person. It doesn't block the schedule.
- **Creators who left:** the list marks a schedule when the directory confirms that the account of its
  creator is deleted or disabled. The mails go on until a person pauses or deletes the schedule.

The older browser app in `console/` still has a renderer for the 38 widget types in
[`widget-capabilities.json`](../../../rule-catalog/reports/widget-capabilities.json), but no service
answers the `/reports` routes that it calls.

### Measured chaos result source

Not built in the Rust version. The design imports only a bounded report of a completed, governed
fault injection, keeps each result as a `report_signal` row, and never turns it into an incident, an
audit entry, or a promotion decision. The database view `operator_chaos_report_signal` for this read
exists (`migrations/services/0158_branches__operator-service__versions__20260921_operator_chaos_report_read.sql`),
but no Rust code writes or reads chaos results through it.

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

The design names these data sources. None of them exists in Rust. Each one would be read-only and
asynchronous, and would wrap one reviewed reader:

| Name | Reads | Sample projections |
|------|-------|--------------------|
| `audit` | the audit ledger | rows, counts by action kind, mode, actor, or correlation, hourly and daily series |
| `report_feed` | the `report_signal` table | rows, counts by severity, category, kind, or resource, latest per resource |
| `security_assessment` | security signals from the same feed | summary value, control status, recommendations, CVEs, sources, gaps, evidence |
| `metric` | a metric provider | series with `group_by`, scalar sum, percentiles |
| `log_query` | a log query provider | rows, counts by severity, pattern groups, hourly series |
| `ontology` | ontology instances and workflow processes | object, link, and process projections |
| `static`, `noop` | memory | a fixed or empty result, for tests |
| `callable` | a function that the fork supplies | whatever the function declares |
| `filesystem_manifest` | a file path | rows and a count; refuses `..` in a path |

The `ontology` data source must pass every object property through its declared `access_scope` and
`purpose_binding` before a widget sees it. The default is the `reader` role with no declared purpose,
so a missing caller context shows less, not more. Report YAML, query parameters, and report variables
can't raise that role or add a purpose. A hidden value uses the shared placeholder.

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

A design for the encoders; none of them exists in Rust. The Console's own PDF and Excel exports are
separate code (see [What the Console shows today](#what-the-console-shows-today)).

| Name | Content-Type | Notes |
|------|--------------|-------|
| `json` | `application/json` | The canonical contract for the front end; UTF-8, compact |
| `markdown` | `text/markdown; charset=utf-8` | Notebook style; HTML in cells is escaped |
| `csv` | `text/csv; charset=utf-8` | Safe against formula injection; flattens tables |
| `html` | `text/html; charset=utf-8` | A standalone `<article>` fragment |
| `text` | `text/plain; charset=utf-8` | Summary for a terminal |
| `ndjson` | `application/x-ndjson` | A header line and one line per widget |
| `xlsx`, `pptx` | Office Open XML | Files only; keep every error and unknown, and never shorten a cell silently |
| `prometheus` | `text/plain; version=0.0.4` | Opt-in; scalar and time series widgets only |
| `pdf` | `application/pdf` | Opt-in; arranges recorded values and adds no analysis of its own |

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

The loader, which isn't built in the Rust version:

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

Not built in the Rust version: the Operator service answers `404` for these paths. The design has
eight `GET` routes under one prefix:

| Route | Purpose |
|-------|---------|
| `GET /reports` | List every report (id, name, description, version, tags, widget count, declared variables) |
| `GET /reports/registry` | Connected data source, widget type, and format names |
| `GET /reports/formats` | Encoder names with their content types |
| `GET /reports/widget-types` | Registered widget type names |
| `GET /reports/datasources` | Registered data source names |
| `GET /reports/health` | Engine diagnostic snapshot (counts and configuration) |
| `GET /reports/{id}` | Full report definition |
| `GET /reports/{id}/render?format=<name>&<vars>` | The rendered payload |

Every route checks the reader role, validates the format name and the variables before any data source
query, and returns `404` for an unknown report and `400` for an unknown format or variable.

## Fork extension recipes

A fork would extend the engine at four points: add a YAML file for a report, register a
`ReportDataSource`, register a `WidgetBuilder` with a matching renderer, or register a
`FormatEncoder`. None of these registration points exists in Rust yet. Today a new report means a
change to the Console files listed in [What the Console shows today](#what-the-console-shows-today).

## Safety and invariants

An implementation must keep these rules:

- **Read-only.** No route on this surface changes anything, and no widget type does either
  ([app-shape.instructions.md § Anti-Patterns](../../../.github/instructions/app-shape.instructions.md#anti-patterns-avoid)).
- **Closed by default.** A variable that isn't declared or isn't on the allowlist is rejected before
  any data source is touched. YAML with an unknown widget type or data source is rejected at load time.
- **One broken widget stays one broken widget.** The rest of the report still renders.
- **Bounded work.** Each widget has a timeout, and the loader and the engine cap the file size, the
  number of files and widgets, and the length of an error message.
- **Safe output.** CSV cells that start with a formula character are prefixed, Markdown and HTML cells
  are escaped, images are limited to raster formats over HTTPS, and report ids match a strict pattern.
- **Finite numbers.** A value that is `NaN` or infinite never reaches the JSON output, a chart scale,
  or a sort order.
- **Honest time and structure.** Timestamps are compared in UTC, epoch numbers sort as numbers, and a
  cycle in a flame graph is dropped instead of breaking the whole report.

## Implementation status

### Implementation scope

| Area | State | Present files | Notes |
|------|-------|---------------|-------|
| Report catalog and schema | in-progress | `rule-catalog/reports/`; `rule-catalog/reports/schema/report.schema.json` | Six YAML reports ship. No Rust code loads them. |
| Engine, registries, widgets, data sources, formats | not-started | none | Not built in the Rust version. |
| Operator report routes | not-started | none | `/reports` answers `404`. |
| Console reports, PDF and Excel export, report mail | implemented | the files in [What the Console shows today](#what-the-console-shows-today) | Four fixed reports read PostgreSQL. They don't use the YAML catalog. |
| Azure Service Health report signals | implemented | `services_rs/core-control-plane/src/service_health_report_signals.rs` and its tests | Off by default. No report reads the stored signals, and no live Azure receipt exists. |
| Measured chaos results, incident RCA dossier, WARA Office files | not-started | none | Not built in the Rust version. |

### Implementation history

The dated history, including the removed Python implementation, is in the
[implementation ledger](../../roadmap-implementation/interfaces/reporting-subsystem.md).

### Remaining work

- [ ] Decide whether the YAML engine is still wanted. If it is, build the loader, the registries, and
  the render route, and move the Console reports onto it. If it isn't, remove
  `rule-catalog/reports/`.
- [ ] Retain a deployed Service Health signal receipt (`FDAI_SERVICE_HEALTH_SIGNALS_ENABLED=1`) that
  shows event signals, the daily re-affirmation, and the `source_gap` posture, and add a report that
  reads `service_health` signals (issue 3003).
- [ ] Build the import of measured chaos results. The open items are in
  [recovery-and-chaos-enforcement](../../roadmap-implementation/decisioning/recovery-and-chaos-enforcement.md#remaining-work).

## Related

- [operator-console.md](operator-console.md) - the read surface that these reports render inside.
- [project-structure.md](../architecture/project-structure.md) - the crates and their dependency rules.
