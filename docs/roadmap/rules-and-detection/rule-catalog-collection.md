---
title: Rule Catalog Collection
---
# Rule Catalog Collection

How FDAI **collects** checklists, best practices, policies, and baselines, and
**normalizes** them into machine-readable YAML for the T0 deterministic engine. This document
answers: *where do rules come from, how are they fetched, and what YAML shape do they take?*

It complements - and does not restate - the normalized schema and conflict handling in
[phase-1-rule-catalog-t0.md](../phases/phase-1-rule-catalog-t0.md) and the rule-catalog principles
in [architecture.instructions.md](../../../.github/instructions/architecture.instructions.md).
The continuous update pipeline is [phase-2-quality-and-t1.md](../phases/phase-2-quality-and-t1.md).

> Everything here is customer-agnostic. Examples use synthetic placeholders only, per
> [generic-scope.instructions.md](../../../.github/instructions/generic-scope.instructions.md).

> **Status (2026-12-27):** The collected rules and their YAML files are in the repository, but the collector, the
> importers, the watcher, and the shadow evaluation were Python and aren't built in Rust. New content is added by
> a reviewed change to the files. Rust loads the reviewed rules
> ([`catalog_materializer.rs`](../../../services_rs/core-control-plane/src/catalog_materializer.rs)); the Console refreshes the public lists of
> Microsoft, CISA, and NVIDIA itself ([`live_cve_feed.rs`](../../../console_rs/src/repos/governance/live_cve_feed.rs)). When one source does not answer, its earlier
> entries stay with their own date. Settings, Environment, Vulnerability data shows every list with its age.

## What We Collect

Four distinct artifact kinds, each normalized to its own YAML shape but sharing `provenance`:

| Kind | Examples | Used by |
|------|----------|---------|
| **Rule / check** | a single testable control (e.g. "storage must deny public access") | T0 policy evaluation |
| **Best practice** | a recommendation with rationale, often multi-check (e.g. WAF pillar guidance) | T0 checklist + grounding citations |
| **Config baseline** | a hardened reference set for a resource type (e.g. a cluster hardening baseline) | T0 drift / what-if |
| **Measurement baseline** | recorded KPI values for a reference agent on the frozen scenario set | goals-and-metrics comparison |

Framework definitions sit beside these four evidence-bearing artifacts. They preserve the pinned
CAF and WAF hierarchy, source identity, mapping state, and exact completeness scope without becoming
an evaluation verdict. Azure WAF maps all 59 coded checklist recommendations to `BestPractice`
records. CAF records seven adoption methodologies and eight landing-zone design areas as
reference-only controls until a deployment supplies applicability and typed evidence.

WARA uses the Azure Proactive Resiliency Library (APRL) rather than a separate closed question
catalog. FDAI imports all pinned APRL recommendation metadata, including resource type, advisory
impact, product-group verification, automation availability, tags, source digest, and optional
Azure Resource Graph query digest. All 143 automated query bodies, 229 inert manual reference
bodies and 21 null references are accounted for separately from framework metadata. An APRL recommendation
does not become an executable Rule until it passes the normal Rule, evidence, semantic, regression,
shadow, and promotion gates.

The derived [WARA assessment crosswalk](wara-assessment.md) consumes this pinned catalog without
rewriting it. It accounts for active and disabled lifecycle records separately, stores external
query bodies apart from framework metadata, and adds conservative applicability, evidence, and
mapping reviews. Collection success still does not prove workload satisfaction.

The shared [WAF and CAF assessment catalog](framework-assessment.md) similarly keeps definition,
applicability, mapping, evaluation, and satisfaction separate. It derives 59 WAF evidence
specifications from the pinned Best Practice controls and adds 15 reviewed CAF estate
specifications without turning either framework into a compliance standard.

The first three feed the deterministic engine. The fourth is the **performance baseline** from
[phase-0-instrumentation.md](../phases/phase-0-instrumentation.md) - a different concept that shares
this document only because both are "baselines"; keep them separate in storage and schema.

## Collection Sources

Grouped by origin. Each source has a **collector** that maps its native format to the normalized
schema and stamps `provenance`. `resource-type` is normalized to a CSP-neutral vocabulary.

| Group | Sources | Native format | Fetch method |
|-------|---------|---------------|--------------|
| Azure-native | WAF checklists, WARA/APRL, AKS Baseline, MCSB, Azure Policy built-in initiatives, Advisor, Defender recommendations | YAML / JSON / ARM policy / docs | pinned git source, REST API, policy definitions export, docs repo |
| Cloud-neutral / OSS | CIS Benchmarks, OPA/Gatekeeper libraries, Cloud Custodian policies | PDF/spreadsheet, Rego, YAML | git clone, package registry, licensed download |
| IaC scanners | Checkov, tfsec, KICS, Trivy | built-in rule packs (YAML/JSON/Go) | git clone, package registry |
| Kubernetes | kube-bench, Gatekeeper constraint templates | YAML | git clone |
| Code quality | SonarQube rulesets, Roslyn analyzers, ESLint | XML/JSON | package registry, API |
| FinOps / cost | Advisor cost recommendations, cost-anomaly heuristics, FOCUS-aligned tagging/budget controls | JSON / authored | REST API, authored |
| DR / resilience | resiliency-review checklists, backup/replication controls, chaos-experiment templates | JSON / YAML / docs | REST API, git clone, docs repo |
| Detection / signals | anomaly baselines and thresholds, forecast targets, correlation keys (feed the detectors in observability-and-detection) | authored / JSON | authored |
| AWS / GCP (TBD) | AWS Well-Architected / Config managed rules, GCP Recommender / Policy Controller | JSON | REST API, git - **deferred**, non-Azure targets are TBD (see [FDAI Core Principles](../../../.github/copilot-instructions.md#fdai-core-principles-must)) |

The FinOps and DR/resilience rows exist because the control plane spans Resilience, Change
Safety, and Cost Governance; a sources table covering only security/config would leave two of
the three verticals uncollected. The Detection/signals row supplies the baselines, thresholds,
and correlation keys
consumed by [observability-and-detection.md](observability-and-detection.md) (anomaly, forecast,
correlation, RCA). Mapping controls to regulatory frameworks (NIST/PCI/ISO) is deferred - see
[Open Decisions](#open-decisions).

### MCSB controls and implementation coverage

FDAI stores Microsoft Cloud Security Benchmark (MCSB) controls separately from executable rules.
One benchmark control can need several rules, runtime observations, and manual evidence records;
some strategy or process controls cannot be evaluated from resource configuration alone.

| Version | Imported controls | Azure Policy profile refs | Status |
|---------|------------------:|--------------------------:|--------|
| `v1` | 86 across 12 domains | 222 versioned + 169 current | complete control import |
| `v2-preview` | 81 across 12 domains | 410 | complete preview definitions; mappings pending |

The v1 crosswalk currently classifies 16 controls as partially automated, 9 as manual evidence,
and 61 as unmapped. No control is labeled fully automated because the mapped checks cover only part
of each technology-neutral control. These values describe FDAI implementation coverage, not whether
a workload passes MCSB. Runtime compliance needs authoritative observed evidence and remains a
separate evaluation.

The v2 preview catalog pins 81 controls from 12 Microsoft Learn domain pages, including the seven
new Artificial Intelligence Security controls. All 81 remain `unmapped` until each v2 mapping is
reviewed. FDAI does not transfer a matching v1 control id into v2 automatically.

The versioned artifacts live under `rule-catalog/compliance/mcsb/`:

- `controls.yaml` owns benchmark identity, version, source pin, and control definitions.
- `source_documents` pins the URL, source commit, and content hash for every v2 domain page.
- `crosswalk.yaml` owns reviewed links to FDAI rules, Azure Policy profiles, runtime observations,
  and manual evidence.
- Missing crosswalk entries materialize as `unmapped`; unknown references, duplicate controls,
  invalid domain prefixes, and contradictory coverage fail closed.

Both definition files were generated by Python importers
([`import_mcsb_workbook.py`](https://github.com/dotnetpower/fdai/blob/68d2b06b9568f35a92428a00fd1daf81e3261053/_archive/python/scripts/catalog/import_mcsb_workbook.py) from the v1 workbook,
[`import_mcsb_learn.py`](https://github.com/dotnetpower/fdai/blob/68d2b06b9568f35a92428a00fd1daf81e3261053/_archive/python/scripts/catalog/import_mcsb_learn.py) from a bounded Learn allowlist). The importers are
gone and Rust has no replacement, so a new benchmark version needs a reviewed change to `controls.yaml`.

MCSB v1 and v2 remain independent versions; a v1 mapping is never relabeled as v2 coverage.

### Security Sources (deep)

Security is the highest-severity category and draws from more sources than any other, so it is
enumerated explicitly. Each still normalizes to the common schema with `category: security`.

| Layer | Sources | Native format | Fetch method |
|-------|---------|---------------|--------------|
| Cloud posture | MCSB, Defender for Cloud recommendations, Azure Security Benchmark, CIS cloud benchmarks | JSON / policy / docs | REST API, git, licensed download |
| Vulnerability / threat intel | NVD/CVE (with CVSS base score), CISA KEV catalog, EPSS, GitHub Advisory Database, OSV | JSON feed | REST API, git |
| Threat modeling | MITRE ATT&CK, MITRE D3FEND (technique → control mapping) | STIX / JSON | REST API, git |
| Standards / frameworks | NIST SP 800-53, ISO 27001, PCI-DSS, SOC 2, CIS Controls | spreadsheet / docs | docs / licensed download (redistribution per source) |
| Identity / access | least-privilege role baselines, context-based (conditional) access baselines, RBAC drift checks | authored / JSON | authored, REST API |
| Application / code | OWASP Top 10, OWASP ASVS, SAST/DAST rulesets, secret-scanning rules (gitleaks/trufflehog) | JSON / YAML | git, package registry |
| Supply chain | Trivy/Grype vuln DB, SBOM policy (CycloneDX/SPDX), signature policy (Sigstore/cosign), provenance attestation (SLSA/in-toto) | JSON / YAML | git, package registry |
| Network | NSG/firewall exposure rules, TLS/cipher policy, private-endpoint enforcement | authored / policy | authored, REST API |

Notes:

- **Freshness**: vulnerability sources (NVD/CVE, KEV, OSV, EPSS) are time-sensitive - they change
  daily and KEV entries carry remediation due-dates - so their manifests set the shortest watcher
  cadence and are the motivating case for the Phase 2 watcher. Phase 1 on-demand fetches are
  treated as potentially stale, not authoritative for currency.
- **Severity derivation is deterministic**, not ad hoc: for vulnerability rules `severity` is a
  pure function of the pinned **CVSS base score** (`>= 9.0` → `critical`, `>= 7.0` → `high`,
  `>= 4.0` → `medium`, else `low`), and **KEV presence escalates to `critical`**. The CVSS
  version used (v3.1 or v4.0) is recorded on the rule (e.g. `parameters.cvss_version`) so a score
  is reproducible. Non-vuln rules take a source/category default severity, not this mapping.
  This escalation applies to catalog rule severity only. Code-security findings keep severity
  intrinsic and let KEV raise priority and due date instead; see
  [Code Security Findings](../operations/code-security-findings.md#severity-model).
- **Threat mappings**: MITRE ATT&CK technique ids and D3FEND control ids attach to a rule as
  mapping tags via the compliance/threat crosswalk (see [Open Decisions](#open-decisions)), never
  as executable `check_logic`.
- **Standards licensing differs per source**: some are public-domain and redistributable
  (e.g. NIST SP 800-53), others are **reference-only** because their text is licensed (e.g. CIS,
  ISO 27001, PCI-DSS). For a reference-only standard we author the check and cite the control id
  via `provenance` and the compliance crosswalk; `redistribution` is set per-source, never
  assumed.

### Database Sources and Rules

Databases are **stateful**, so their rules span three concerns - security, DR, and
configuration - and must never be treated like stateless resources. This subsection is
enumerated because DB coverage is otherwise easy to under-specify.

| Concern | What is collected | Example sources |
|---------|-------------------|-----------------|
| DB security | encryption at rest (TDE/CMK), TLS-in-transit enforcement, auth mode (identity-only, no shared secrets), firewall / private endpoint, least-privilege DB roles, audit logging, secret rotation | CIS benchmarks per engine (SQL Server, PostgreSQL, MySQL, MongoDB, Oracle), cloud DB security baselines, MCSB data controls |
| DB DR / resilience | PITR enabled + retention window, geo-replication / read-replica present, backup schedule + evidence a restore rehearsal passed within a retention window, replication-lag threshold, RPO/RTO objective compliance, integrity-verification evidence after failover | resiliency-review checklists, backup/replication control catalogs, authored DR rules |
| DB configuration | parameter hardening, connection/session limits, logging/slow-query settings, version/patch currency, public-network-access disabled | CIS DB benchmarks, engine hardening guides |

DB rules use CSP-neutral `resource_type` values such as `sql-database`, `postgresql-server`,
`nosql-database`, and `cache`. These encode the **DB engine family** (engine-neutral across CSPs,
not a vendor resource path), so per-engine CIS controls stay reproducible without leaking an ARM
path; the DB-security concern maps to `category: security`, DB-DR to `category: reliability`, and
DB-configuration hardening to `category: config-drift`. DR rules are cross-linked to
[phase-3-integrated-loop.md](../phases/phase-3-integrated-loop.md) (deep DB-DR: restore-into-isolated-env,
integrity verification, RPO/RTO measurement) - the catalog encodes the *checks* over recorded
evidence; the phase-3 scheduler runs the *tests* (the rehearsal and failover themselves).

Two DB rule examples (customer-agnostic placeholders):

```yaml
schema_version: 1.0.0
id: sql-database.tde-required
version: 1.0.0
source: mcsb
severity: high
category: security
resource_type: sql-database
check_logic:
  kind: rego
  reference: policies/sql_database/tde_required.rego
remediation:
  template_ref: remediation/sql_database/enable_tde.tftpl
  cost_impact_monthly_usd: 0
remediates: remediate.enable-tde
provenance:
  source_url: https://example.com/db-benchmark/controls/2.1
  source_version: v1.0.0
  resolved_ref: "0000000000000000000000000000000000000000"
  content_hash: "sha256:0000000000000000000000000000000000000000000000000000000000000000"
  license: LicenseRef-reference-only
  redistribution: reference-only
  retrieved_at: 2026-07-03T00:00:00Z
  mapped_by: catalog-team
```

```yaml
schema_version: 1.0.0
id: postgresql-server.point-in-time-restore
version: 1.0.0
source: waf
severity: high
category: reliability
resource_type: postgresql-server
parameters:
  min_retention_days: 7
check_logic:
  kind: rego
  reference: policies/postgresql/point_in_time_restore.rego
remediation:
  template_ref: remediation/postgresql/raise_backup_retention.tftpl
  cost_impact_monthly_usd: 0
remediates: remediate.enable-backup-protection
provenance:
  source_url: https://example.com/dr-catalog/postgresql
  source_version: v1.0.0
  resolved_ref: "0000000000000000000000000000000000000000"
  content_hash: "sha256:0000000000000000000000000000000000000000000000000000000000000000"
  license: Apache-2.0
  redistribution: embeddable
  retrieved_at: 2026-07-03T00:00:00Z
  mapped_by: catalog-team
```

> DB DR rules encode *checks* (is PITR on within the retention window, is a geo-replica present,
> is lag within threshold); they never execute a failover. Executing and verifying failover is
> the phase-3 scheduler's job under its safety invariants. Each rule is a **single testable
> control** (per the definition at the top of this doc): geo-replica presence and
> replication-lag-within-`max_replica_lag_seconds` are **separate** rules, optionally grouped by
> a `config-baseline`, not folded into the PITR rule above. The `parameters` field shown here is
> set per-assignment by an administrator - see [rule-governance.md](rule-governance.md).

### Licensing (read before adding a source)

- Some sources (notably **CIS Benchmarks**) restrict redistribution of their content. The
  collector MUST **not** commit source text, PDFs, spreadsheets, screenshots, **derived excerpts,
  or embeddings / vector indexes built from that text**. Store only the **normalized rule logic
  we author** plus a `provenance` reference (URL, resolved commit/digest, version, retrieved-at,
  content hash) pointing back to the licensed source.
- Each manifest carries two independent fields: `license` - an **SPDX identifier** for OSS
  (e.g. `Apache-2.0`) or `LicenseRef-reference-only` for restricted sources - and
  `redistribution` (`embeddable` | `reference-only`). `redistribution`, not the license name,
  drives enforcement: a `reference-only` source may contribute authored logic plus provenance,
  but its raw content is blocked from the tree.
- **Current enforcement:** manifests and normalized artifacts carry strict `license` and
  `redistribution` fields. The collector permits reference-only fetch and hash only in `--dry-run`
  mode, and the repository gate rejects any tracked source body beside a reference-only snapshot
  manifest. Semantic-surface generation also rejects declared reference-only raw text. This
  declaration-bound gate doesn't claim to detect arbitrary unclassified restricted text, so review
  and the existing secret/customer-data gates remain required
  ([generic-scope.instructions.md](../../../.github/instructions/generic-scope.instructions.md)).
- **Untrusted content**: source-provided text (rationale, descriptions) is untrusted input - it
  may carry secrets or prompt-injection. It is stored as inert data, length-bounded and scanned,
  is never treated as instructions, and any downstream LLM use of it passes the T2 quality gate
  ([architecture.instructions.md](../../../.github/instructions/architecture.instructions.md)).
- No source content bypasses the customer-agnostic rule; collectors reject any imported text
  carrying customer identifiers.

## Collector Architecture

Each source is described by a **source manifest** (config, not code) and processed by a generic
pipeline, so adding a source is mostly declarative.

```text
source manifest ─► fetch ─► verify ─► parse ─► map to schema ─► provenance stamp ─► validate ─► dedupe ─► catalog
                   (pin+auth) (hash/sig) (parser plugin)                        (strict JSON Schema)  (by id)
```

- **fetch**: an adapter pulls from the source (REST, `git clone`, package registry, or licensed
  download). It MUST authenticate via an injected secret-store reference (never a committed
  credential); pin to an **immutable** revision (a git commit SHA or artifact digest, not a
  mutable tag/branch) and record the resolved revision; handle pagination and rate limits
  (respect `Retry-After`, back off) for REST sources; and apply a timeout with bounded retry.
  On fetch failure it **fails closed** - a partial fetch never produces a partial catalog.
  Cadence is on-demand in Phase 1; a scheduled watcher in Phase 2.
- **verify**: check the fetched artifact's integrity (checksum/signature where the source offers
  one) and record the computed `content_hash`; a mismatch aborts that source.
- **parse**: a format-specific reader (Rego, YAML, JSON, policy definition, docs), selected by
  the manifest `parser` key, → intermediate. Parsers are plugins behind one interface, so a new
  native format is additive; an unknown/unregistered `parser` fails validation.
- **map**: transform to the normalized schema; unmappable fields are dropped, not invented.
- **provenance stamp**: record `source_url`, `resolved_ref` (commit/digest), `source_version`,
  `retrieved_at`, `content_hash`, `license`, and `mapped_by`.
- **validate**: the candidate YAML MUST pass its per-kind JSON Schema (strict,
  `additionalProperties: false`, applied to the parsed YAML document) or it is rejected; one
  invalid entry fails the whole source run (fail-closed) rather than landing partially.
- **dedupe**: collapse by `id`, merging `provenance` for identical authored logic. This is
  **collection-time** dedup; **evaluation-time** conflict/precedence across distinct rules is a
  separate stage in
  [phase-1-rule-catalog-t0.md](../phases/phase-1-rule-catalog-t0.md#deduplication-conflict-and-precedence).
- **collect mode**: incremental by default (only controls whose `content_hash` changed); a
  control removed upstream is **tombstoned/retired** with a version bump, never silently
  dropped. A full re-collection is available for a from-scratch rebuild.
- **land (Azure Policy)**: `collect_cli --land-collected rule-catalog/collected/azure-builtin`
  parses the pinned snapshot and writes inert `expression` Rules with the snapshot's commit as
  `resolved_ref`, its collection time as `retrieved_at`, and each definition's SHA-256 as
  `content_hash`. Identity is keyed by the policy definition name: an already collected policy
  keeps its Rule id and path. A new policy whose id or path collides gets an id and path suffixed
  with the first eight hex characters of its GUID; one that still collides isn't landed and is
  reported. Every document must pass the Rule schema before any file is written. A policy missing
  from the snapshot is kept and reported as withdrawn until tombstoning exists.

Authored Rego lives in the **top-level** `policies/` (consumed by T0 and the verifier) and is
referenced by `check_logic.reference`; source manifests live under `rule-catalog/sources/`, the
JSON Schemas under [`rule_catalog/schema/`](../../../services_rs/core-control-plane/assets/fdai/rule_catalog/schema), and normalized output under
`rule-catalog/catalog/`. This aligns with [project-structure.md](../architecture/project-structure.md).

## YAML Normalization

Yes - the whole catalog is **YAML**, validated against JSON Schema (JSON Schema is the schema
language; the documents it validates are YAML) and stored as catalog-as-code. JSON is retained
only for wire formats (event/message schemas, API bodies) and runtime artifacts
(`resolved-models.json` materialized from a protected CI variable or supplied path); everything a human authors in `rule-catalog/` is YAML.

### Field Naming and Schema Conventions

YAML keys are **snake_case**; the normalized schema fields in
[phase-1-rule-catalog-t0.md](../phases/phase-1-rule-catalog-t0.md#normalized-schema) are written
kebab-case in prose. They are the **same fields** - the mapping is 1:1, so the two docs are not
contradictory:

| phase-1 field | YAML key |
|---------------|----------|
| `resource-type` | `resource_type` |
| `check-logic` | `check_logic` |
| `id`, `version`, `source`, `severity`, `category`, `remediation`, `provenance` | identical |

- `source` equals a registered manifest `source_id` (the phase-1 `source` enum).
- The normalized `Rule` requires `schema_version` and has no `kind` discriminator. Its strict
  schema is [`rule/schema.json`](../../../services_rs/core-control-plane/assets/fdai/shared/contracts/rule/schema.json). `BestPractice` uses the
  `best-practice` discriminator and the strict schema under [`rule_catalog/schema/`](../../../services_rs/core-control-plane/assets/fdai/rule_catalog/schema).
  Config-baseline and measurement-baseline use the `config-baseline` and `measurement-baseline`
  discriminators and their own strict schemas in the same directory.
- Enums: `severity` ∈ `critical | high | medium | low` (matching phase-1 precedence),
  `category` ∈ `security | reliability | cost | config_drift | compliance`, `redistribution` ∈
  `embeddable | reference-only`. `version` matches a semver pattern; all timestamps are
  RFC 3339 UTC (`...Z`).
- `parameters` is an **optional** object of typed inputs to `check_logic` (e.g. a retention
  threshold, a max replication-lag, a CVSS version tag). Defaults live on the rule; an
  administrator overrides them per-assignment without
  editing the rule - the authoring/assignment model is [rule-governance.md](rule-governance.md).
- **Ontology dispatch fields** are additive and CI-validated at load: `applies_to`,
  `triggered_by`, `evaluates`, `remediates`, `required_interfaces`, `submission_criteria`.
  They let the runtime traverse from a `Signal` to the exact matching rules with two index
  intersections instead of a scan; the full pipeline lives in
  [llm-strategy.md § Rule-to-Decision Lookup Pipeline](../architecture/llm-strategy.md#rule-to-decision-lookup-pipeline).
  `applies_to` is a resource-type list and MUST contain the legacy canonical `resource_type`;
  label/tag filters live separately in `scope_predicates`. A source without narrower signal or
  property metadata receives the explicit `"*"` baseline during normalization. Curators SHOULD
  replace that baseline with concrete values before promotion when the source provides them.
- **`remediates` vs `remediation` - two fields, one concept:** `remediates` is the
  **ActionType id** (M:1) declaring *which category of mutation* this rule proposes;
  `remediation` is the concrete *how*: `{ template_ref, cost_impact_monthly_usd }`. Both fields
  are required together on every `Rule`; the loader resolves `remediates` to a registered
  ActionType and can verify the template path on disk.
- **`alternatives[]` (optional):** a rule MAY declare alternative remediation ActionTypes
  ranked by preference; T0 always uses `remediates` (deterministic-first), and only the
  T2 quality gate - with grounding and mixed-model check - may swap in an alternative,
  never a cheaper tier. Each alternative points to a registered ActionType id, never to a
  free-form action.

  ```yaml
  # illustrative fragment
  remediates: remediate.disable-public-access          # primary, deterministic
  alternatives:
    - remediate.add-firewall-rule                       # T2 may prefer if a tag pins
    - remediate.add-private-endpoint                    #   "keep-public"
  ```
- `provenance` is a shared object on every rule-like kind:
  `{ source_url, source_version, resolved_ref, content_hash, license, redistribution, retrieved_at, mapped_by }`.
  It maps onto phase-1's "source URL/commit, imported-at timestamp, mapping author":
  `resolved_ref` = commit/digest, `retrieved_at` = imported-at, `mapped_by` = mapping author
  (a role/pipeline id, never a person).

### Source Manifest (how to collect one source)

```yaml
schema_version: "1.0.0"
id: example-oss-benchmark
name: Example OSS Benchmark
url_prefix: https://example.com/benchmark
license: LicenseRef-reference-only
redistribution: reference-only
fetch:
  kind: git
  repo: https://example.com/benchmark.git
  revision: "0000000000000000000000000000000000000000"
  subpath: controls/
parser: rule-yaml
cadence: on-demand
```

`fetch.revision` is the immutable commit/digest the fetch pins (shown as an all-zero placeholder).
Credentials are supplied to the fetch adapter through deployment configuration, never this
manifest.

### Rule / Check (normalized)

```yaml
schema_version: "1.0.0"
id: object-storage.public-access.deny
version: "1.0.0"
source: mcsb
severity: high
category: security
resource_type: object-storage
check_logic:
  kind: rego
  reference: policies/object_storage/public_access.rego
remediation:
  template_ref: remediation/object_storage/disable_public_access.tftpl
  cost_impact_monthly_usd: 0
remediates: remediate.disable-public-access
provenance:
  source_url: https://example.com/rules/object-storage-public-access
  resolved_ref: "0000000000000000000000000000000000000000"
  content_hash: "sha256:0000000000000000000000000000000000000000000000000000000000000000"
  license: LicenseRef-reference-only
  redistribution: reference-only
  retrieved_at: "2026-07-05T00:00:00Z"
```

> `remediates` is validated at load time against
> [`rule-catalog/action-types/`](../../../rule-catalog/action-types) by
> [`rule_catalog.schema.rule`](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/services_rs/core-control-plane/src/migrated/fdai/rule_catalog/schema/rule.rs) - an
> unknown ActionType id fails the load, so a rule can never quote a mutation category
> that has no `rollback_contract` / `promotion_gate` declared. Optional `alternatives`
> follows the same rule; the shipped
> [`rule-catalog/catalog/`](../../../rule-catalog/catalog) exercises the primary
> `remediates` on every entry (P1 W-2).

### Best Practice (multi-check recommendation)

```yaml
schema_version: "1.0.0"
kind: best-practice
id: azure-waf.reliability.re-09
version: "1.0.0"
framework: azure-waf
control_id: "RE:09"
title: Implement tested disaster recovery plans
rationale: Recovery plans need current restore and failover evidence.
severity: critical
category: reliability
requirement_mode: all
requirements:
  - kind: artifact
    ref: disaster-recovery-plan
    freshness_days: 180
  - kind: drill
    ref: restore-failover-drill
    freshness_days: 180
  - kind: approval
    ref: reliability-owner
provenance:
  source_url: https://example.com/waf/reliability/checklist
  source_version: "2026-05-29"
  resolved_ref: "0000000000000000000000000000000000000000"
  content_hash: "sha256:0000000000000000000000000000000000000000000000000000000000000000"
  license: CC-BY-4.0
  redistribution: embeddable
  retrieved_at: "2026-07-29T00:00:00Z"
  mapped_by: catalog-team
```

Requirement kinds are `rule`, `probe`, `artifact`, `metric`, `drill`, and `approval`. Strict
catalog loading requires a known-reference registry for every kind used by a control. Missing,
unknown, stale, or failed evidence never becomes an implicit pass. `not_applicable` is an explicit
evaluated outcome, not the absence of evidence.

### Config Baseline (hardened reference set)

```yaml
id: kubernetes-cluster.hardening.baseline
version: 3.1.0
kind: config-baseline
source: example-baseline
resource_type: kubernetes-cluster
controls:
  - kubernetes-cluster.rbac.enabled
  - kubernetes-cluster.api-server.no-public-ip
  - kubernetes-cluster.audit-log.enabled
provenance:
  source_url: https://example.com/baseline/kubernetes
  source_version: v3.1.0
  resolved_ref: "0000000000000000000000000000000000000000"
  content_hash: "sha256:0000000000000000000000000000000000000000000000000000000000000000"
  license: Apache-2.0
  retrieved_at: 2026-07-03T00:00:00Z
  mapped_by: catalog-team
```

The shipped, reviewed example is [`kubernetes-cluster.hardening.baseline.yaml`](../../../rule-catalog/baselines/configuration/kubernetes-cluster.hardening.baseline.yaml), composed from four Rule ids already in `rule-catalog/catalog/`. `controls` names Rule ids, not inline check logic, so this artifact is **not** the runtime resource-attribute drift snapshot (`FrozenConfigurationBaseline`, see [Storage Layout](#storage-layout)). Its deterministic T0 consumer is [`evaluate_configuration_baseline_control_set`](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/services_rs/core-control-plane/src/migrated/fdai/rule_catalog/schema/baseline_catalog.rs), which resolves every `controls` entry against the loaded Rule catalog; the `baseline_deep` step in [`validate-catalog-full.py`](https://github.com/dotnetpower/fdai/blob/68d2b06b9568f35a92428a00fd1daf81e3261053/_archive/python/scripts/catalog/validate-catalog-full.py) runs it over every shipped baseline.

### Measurement Baseline (performance reference - separate store)

```yaml
id: baseline.reference-agent.2026-07
kind: measurement-baseline
scenario_set: v2026.07
reference_agent: reference-agent@1.0.0
window: P30D
metrics:
  cost_per_incident_usd: 0.0
  auto_resolution_rate: 0.0
  mttr_seconds: 0
  human_touchpoints_per_100_events: 0.0
sample_size: 0
provenance:
  measured_at: 2026-07-03T00:00:00Z
  measured_by: phase-0
```

> Values above are placeholder zeros - real numbers are recorded at measurement time per
> [goals-and-metrics.md](../architecture/goals-and-metrics.md); this repo never commits customer-measured values.
> Measurement-baseline entries live in a separate `id` namespace (`baseline.*`) and store
> (`baselines/`), never mixed with rule `id`s or rule schemas.

## Storage Layout

```
fdai/
├── policies/              # authored check-logic (OPA/Rego), consumed by T0 + verifier;
│                         #   referenced by check_logic.reference  (top-level, per project-structure)
└── rule-catalog/          # catalog-as-code (YAML)
    ├── schema/            # extension-kit/skill-bundle catalog-adjacent schemas
    ├── vocabulary/        # canonical CSP-neutral vocabularies (resource-types.yaml, ...)
    ├── action-types/      # ActionType instances quoted from rules' `remediates` field
    ├── best-practices/    # multi-evidence checklist controls with framework provenance
    ├── rule-sets/         # version-pinned governance initiatives for atomic rules
    ├── sources/           # one folder per source: manifest (.yaml) + collector + parser
    │   └── <source>/
    ├── remediation/       # remediation templates referenced by remediation.ref
    ├── catalog/           # normalized, version-pinned YAML output (catalog-as-code)
    └── exemptions/        # time-boxed, audited exemption artifacts

  services_rs/core-control-plane/assets/fdai/rule_catalog/schema/   # JSON Schemas
```

Authored Rego is **not** nested under `rule-catalog/`; it lives in the top-level `policies/`
consumed by T0 and the verifier, exactly as in
[project-structure.md](../architecture/project-structure.md). The continuous updater isn't in Rust.

In the Python version, a verified watcher run also mirrored each source's snapshot tree to a private, content-addressed Blob store when configured ([`snapshot_mirror.py`](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/services_rs/core-control-plane/src/migrated/fdai/rule_catalog/pipeline/snapshot_mirror.rs), [`delivery/azure/rule_catalog_snapshot_store.py`](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/services_rs/core-control-plane/src/migrated/fdai/delivery/azure/rule_catalog_snapshot_store.rs)), and, when a GitHub token was configured, opened one **review-only, draft** pull request per source describing that mirrored evidence - never `rule-catalog/catalog` or `rule-catalog/baselines` content - ([`rule_catalog/pipeline/review.py`](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/services_rs/core-control-plane/src/migrated/fdai/rule_catalog/pipeline/review.rs), [`delivery/gitops_pr/collection_review.py`](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/services_rs/core-control-plane/src/migrated/fdai/delivery/gitops_pr/collection_review.rs)), reusing the existing `RemediationPrPublisher` / `GitOpsPrAdapter` GitOps seam. Landing new catalog content still requires a separate, human-reviewed catalog-as-code change.

- `vocabulary/resource-types.yaml` - the enumerated CSP-neutral `resource_type` identifier
  set every rule quotes from. Rename → catalog-wide migration; add → governance PR. JSON Schema:
  [`resource_types.schema.json`](../../../services_rs/core-control-plane/assets/fdai/rule_catalog/schema/resource_types.schema.json).
- `action-types/*.yaml` - one file per ontology `ActionType` instance. `default_mode`
  MUST be `shadow` in upstream and `promotion_gate` MUST be present. The JSON Schema is the shared ontology
  schema [`ontology/action-type.json`](../../../services_rs/core-control-plane/assets/fdai/shared/contracts/ontology/action-type.json).

### Semantic axes

`vocabulary/signal-types.yaml` maps bounded raw-event patterns to reviewed `SignalType` ids. It
contains exactly one baseline type for unmatched events, so T0 coverage remains explicit instead
of relying on `*`. Rule `evaluates` values use canonical `Property` identities.

The Python check that compared these properties with the authored Rego
([`sync-rule-semantics.py`](https://github.com/dotnetpower/fdai/blob/68d2b06b9568f35a92428a00fd1daf81e3261053/_archive/python/scripts/catalog/sync-rule-semantics.py)) is gone. Neither `scripts/verify.sh` nor CI
makes this comparison today, so review it by hand when a rule or its policy changes.

## Validation and Trust

- Every normalized entry MUST validate against its **strict** per-kind JSON Schema
  (`additionalProperties: false`) in CI; one invalid entry fails the source run (fail-closed)
  and blocks the merge.
- `provenance` is mandatory on every entry for auditability and rollback, and its
  `content_hash` is verified against the fetched artifact.
- **License / redistribution gate**: CI blocks verbatim `reference-only` source text and
  requires a valid `license` (SPDX or `LicenseRef-reference-only`) + `redistribution` value on
  each manifest.
- **Change-tracking**: a rule's `version` bumps when its resolved source content changes
  (a `content_hash` delta); an upstream removal is recorded as a tombstoned/retired entry, not a
  silent delete, so a rule set stays revertible.
- **Untrusted input**: collected source text is data, never instructions; it is length-bounded,
  secret/customer-data scanned, and only reaches an LLM through the T2 quality gate
  ([architecture.instructions.md](../../../.github/instructions/architecture.instructions.md)).
- Deduplication, conflict, and precedence are deterministic and defined in
  [phase-1-rule-catalog-t0.md](../phases/phase-1-rule-catalog-t0.md#deduplication-conflict-and-precedence);
  the continuous collect → shadow-eval → regression → promote/rollback gate is
  [phase-2-quality-and-t1.md](../phases/phase-2-quality-and-t1.md).
- Secret scanning and the customer-agnostic regex checks run on all collected fixtures and
  catalog output ([generic-scope.instructions.md](../../../.github/instructions/generic-scope.instructions.md)).

## Autonomous Rule Discovery

The complete candidate-generation loop, verification requirements, override feedback, safety
boundaries, and CandidateGuard behavior live in
[Autonomous Rule Discovery](rule-catalog-autonomous-discovery.md).
## Open Decisions

- [x] Each shipped source manifest declares `redistribution` from its reviewed license. A new source
      cannot collect until the same review classifies it as `embeddable` or `reference-only`.
- [x] Parser plugins are demand-driven. Implement a reserved parser only when an approved source
      manifest selects it; otherwise `ParserNotImplementedError` is the required fail-closed result.
- [x] Compliance-framework mappings use a separate versioned crosswalk artifact. The MCSB v1 and
      v2-preview crosswalks are the shipped precedent; Rule records don't acquire framework tags.
- [x] MITRE ATT&CK and D3FEND mappings use the same separate crosswalk pattern when an approved
      source arrives. They don't add a dedicated field to the Rule schema.
- [x] A vulnerability source uses the CVSS version it publishes, preferring v4.0 and retaining
      v3.1 when v4.0 is absent. The source manifest carries that version. KEV membership is a
      separate observed boolean and can only preserve or raise mapped severity.
- [x] Database-engine specialization uses `parameters.engine` on a shared neutral resource type
      unless the engines have different operational semantics that justify separate reviewed
      resource types.
- [x] An upstream removal keeps the last reviewed Rule and changes its governed assignment to
      `disabled`; the source revision and removal evidence remain in provenance. Silent deletion
      and an unreviewed tombstone format are not supported.
- [x] HTTP sources require `expected_sha256`; Git sources pin an immutable resolved commit; local
      sources require reviewed repository content. A source without one of these integrity anchors
      remains reference-only and cannot enter automated promotion.
- [x] Loop-generated candidates use 14 shadow days, 100 samples, 0.98 reviewed accuracy, and zero
      policy escapes by default, enforced by `ShadowDwellThresholds`.
- [x] The discovery scheduler runs in stable hourly buckets with at most 500 candidates and a
      five-minute cycle deadline. Token ceilings belong to the injected model adapter's governed
      budget; a source cycle cannot grant or bypass that budget.
- [x] Phase 2 observes override, human-approval, shadow, and audit-outcome signals. Rollback
      correlation joins in Phase 3 only when its independently verified outcome evidence exists.

## Related docs

| To learn about | Read |
|----------------|------|
| Delivery status and remaining work | [Implementation ledger](../../roadmap-implementation/rules-and-detection/rule-catalog-collection.md) |
| Scope-aware WARA evaluation | [WARA Evidence-Governed Assessment](wara-assessment.md) |
