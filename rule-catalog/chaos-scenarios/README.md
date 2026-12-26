# `rule-catalog/chaos-scenarios/`

Catalog-as-code for FDAI fault-injection scenarios.

Data-only YAML tree. Loader + validator live in
[`services/core-control-plane/src/fdai/core/chaos/scenario_catalog.py`](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/crates/core/fdai-domain-core/src/migrated/chaos/scenario_catalog.rs).
Design memo:
[`docs/internals/sre-scenario-library-scaling.md`](../../docs/internals/sre-scenario-library-scaling.md).

## Layout

```
rule-catalog/
├── chaos-scenarios/
│   ├── schema/                       # JSON Schema for one scenario YAML
│   │   └── chaos-scenario.schema.json
│   ├── collected/                    # inbound; NOT loaded by default
│   │   ├── azure-chaos-studio/
│   │   ├── aws-fis/
│   │   ├── chaos-mesh/
│   │   ├── kubernetes-docs/
│   │   ├── litmus/
│   │   ├── postmortems/
│   │   ├── synthesized/              # deterministic combinator output
│   │   └── gpu/                      # GPU-domain scenarios (usually shadow-only)
│   ├── evidence/                     # sanitized tracked summary, never raw live data
│   └── promoted/                     # gate passed; loaded at startup
├── chaos-scenarios-custom/           # fork-only additions
└── chaos-scenarios-overrides/        # fork-only parameter overrides
```

## Scenario shape

Every YAML file MUST validate against
[`schema/chaos-scenario.schema.json`](schema/chaos-scenario.schema.json).

Minimum example:

```yaml
id: chaos.aks.pod-kill-mild
version: 1
provenance:
  source: chaos-mesh
  synthesis_method: collected
category: compute
target_type: pod
fault_family: stop
intensity: mild
duration_seconds: 360
expected_signal: pod_restart      # must be in core/detection/signals.py
injector: chaos-mesh:PodChaos
blast_radius_cap: 1
rollback_note: "ReplicaSet reschedules the killed pod."
gates:
  shadow_status: pending
  enforce_status: null
requires_hardware: false
```

## Rules

- **Signals**: `expected_signal` MUST match a registered `SIGNAL_*` in
  [`services/core-control-plane/src/fdai/core/detection/signals.py`](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/crates/core/fdai-domain-core/src/migrated/detection/signals.rs).
  The loader rejects unknown signals.
- **Injectors**: `injector: needs-injector` is allowed only in `collected/`;
  scenarios with that value cannot land in `promoted/`.
- **Runtime gate**: a scenario under `promoted/` or the fork-owned
  `chaos-scenarios-custom/` MUST use an executable injector and carry
  `gates.shadow_status: passed`; the loader rejects pending or failed entries.
- **Promotion evidence**: enforce eligibility is projected from append-only
  `ScenarioPromotionEvidence` records bound to scenario ID, scenario version,
  runner version, and the complete catalog fingerprint. Saga records validated
  shadow evidence, Mimir requests approval and changes promotion state, and a
  Var approval reference is required before `enforce_eligible`.
- **Detection-only scenarios**: `probe-only:*` entries read an injected provider
  seam without perturbing or holding a target. They still require promotion
  evidence before an enforce-mode validation and never imply a substrate change.
- **Hardware gate**: `requires_hardware: true` scenarios MAY sit indefinitely
  with `enforce_status: pending`; they are still loadable and shadow-testable.
- **Fork boundary**: upstream ships `collected/` + `promoted/` only. Forks
  add or override in `chaos-scenarios-custom/` and `chaos-scenarios-overrides/`
  (fork-only paths). Upstream MUST NOT touch either.
- **Override validation**: the loader revalidates the complete merged scenario
  after applying an override. An override cannot introduce an unknown signal,
  invalid schema value, non-executable marker, or unpassed runtime shadow gate.
- **No customer values**: scenarios stay CSP-neutral and customer-agnostic.
  `target_selector` is an opaque `<type>:<name>` handle, never a real
  resource name.

## Compiled artifact

[`scripts/catalog/build-symptom-index.py`](https://github.com/dotnetpower/fdai/blob/68d2b06b9568f35a92428a00fd1daf81e3261053/_archive/python/scripts/catalog/build-symptom-index.py) builds
the committed `chaos-scenarios.index.json` snapshot from `load_all()` by
default. Pass `--promoted-only` for a runtime-only snapshot. Runtime callers
can also rebuild the index in memory from `load_promoted()` or load a snapshot.
The catalog CI gate rejects a stale committed snapshot.

## Validation evidence

The retention model uses both a tracked summary and an external full bundle.
`evidence/catalog-validation-summary.json` contains only scenario IDs, versions,
bounded outcomes, safe measurements, and the catalog fingerprint. Full live-run
bundles belong in CI or release artifacts with a 90-day retention period; the
tracked summary records their SHA-256 digest when one exists. The catalog gate
rejects a summary after any scenario body or version changes.

`evidence/sre-agent-s1-s14-validation-summary.json` applies the same retention
boundary to the S1-S14 live campaign. It keeps scenario IDs, decisions, bounded
measurements, recovery and cleanup states, provenance digests, and the source
ledger SHA-256 digest. It omits targets, approval text, source identities,
residual text, and event payloads. The full ledger and source document remain in
private external evidence storage.

Generate the current dispatchability summary without a substrate:

```bash
python scripts/catalog/run-catalog-scenario.py --dry-run \
  --evidence-summary rule-catalog/chaos-scenarios/evidence/catalog-validation-summary.json
```

Generate the tracked S1-S14 summary only after the full private ledger passes
its replay and evidence checks:

```bash
.venv/bin/python scripts/quality/repository/validate-sre-scenario-evidence.py \
  <private-ledger.json> \
  --summary-output \
  rule-catalog/chaos-scenarios/evidence/sre-agent-s1-s14-validation-summary.json
```

The canonical execution path remains
[`scripts/catalog/run-catalog-scenario.py`](https://github.com/dotnetpower/fdai/blob/68d2b06b9568f35a92428a00fd1daf81e3261053/_archive/python/scripts/catalog/run-catalog-scenario.py).
Its `--run`, `--run-sweep`, and `--run-all` modes delegate only through the
injected `GovernedChaosExecutionAdapter` and refuse with a structured report when
no deployment provider is installed. The command still calls the adapter directly
rather than through the Core proposal, risk, Var, and Thor pipeline; see
[Governed execution path](../../docs/roadmap/decisioning/recovery-and-chaos-enforcement.md#governed-execution-path).
`--close` releases a target held by an escalated or orphaned run only through a
separate, audited closure approval (`FDAI_CHAOS_CLOSURE_APPROVAL_REF`) by a
distinct Var approver; the run's own enforce approval is refused.
`--run-sweep`, and a reference scenario id passed to `--run`, select reviewed
catalog entries through `fdai.core.chaos.reference_sweep`. Each reference
scenario maps to the `mild` entry that raises the same `expected_signal`; the
catalog entry's parameters, caps, and rollback note govern the run. Selection
grants no authority, so an unpromoted or unbound sweep still refuses.
Runs that produced a measured experiment also write `enforce-report.json`, the
importable contract `fdai.delivery.chaos.enforce_report` reads into the durable
report feed. `scripts/catalog/measure-detection-latency.py` still refuses every
live run with exit status 3 until its measurement is ported onto the adapter.
One-off campaign runners under ignored or private paths are investigation
artifacts, not a second runtime or promotion path.
