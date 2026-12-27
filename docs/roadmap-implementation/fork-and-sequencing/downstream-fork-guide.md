# Downstream Fork Guide implementation ledger

This delivery ledger preserves reviewable implementation scope, append-only transitions,
and resumable work while the roadmap owner remains focused on normative design.

> **Not revalidated since the Rust cutover:** No record in this ledger is newer than 2026-12-08, when
> the Python implementation was removed. An `implemented` or `validated` row can describe that
> removed code. Confirm it in the Rust sources before you rely on it, then append a dated row. The
> [constitution traceability register](../../../config/constitution-traceability.json) holds the current state.

## Implementation status

### Implementation scope

| Area | State | Evidence | Notes |
|------|-------|----------|-------|
| Framework-surface and integrity protection | implemented | [`framework-surface.txt`](../../../scripts/lib/framework-surface.txt), [`check-protected-paths.sh`](../../../scripts/integrity/check-protected-paths.sh), [`check-integrity.sh`](../../../scripts/integrity/check-integrity.sh) | The machine-readable locked set drives the fork guard and offline integrity check. |
| Supported seam recipes and example vertical | implemented | [Fork Seam Recipes](../../roadmap/fork-and-sequencing/downstream-fork-seam-recipes.md), [Example Vertical](../../roadmap/fork-and-sequencing/downstream-fork-example-vertical.md), [`test_change_summary_example.py`](https://github.com/dotnetpower/fdai/blob/68d2b06b9568f35a92428a00fd1daf81e3261053/_archive/python/services/core-control-plane/tests/verticals/test_change_summary_example.py) | The guide routes concrete downstream work through existing seams and a tested generic example. |
| Stable optional-package facades | implemented | `config/package-assurance.json`; existing Code Assurance and Cost Governance facades; independent-service checks | Fork composition can use reviewed authority-neutral public exports without editing Core or coupling discoverability to runtime authority. |
| Deployment-specific adapters and promotion evidence | not-applicable | [Customer-Agnostic Scope](../../../.github/instructions/generic-scope.instructions.md) | These belong to each downstream distribution and deployment, not this upstream procedural guide. |

| CI execution profile independence | implemented | `config/ci-runner-pools.json`, CI workflow selectors and `test_ci_pool_routing.py` in the current change | Fork signals do not enable pools, change publication authority or select a deployment target. Explicit operator configuration and independently verified pool acceptance remain separate from distribution customization. |

### Implementation history

| Date | State | Change | Evidence | Remaining |
|------|-------|--------|----------|-----------|
| 2026-10-31 | implemented | Eliminated the redundant second `python3` process spawn in `scripts/integrity/check-integrity.sh` by returning `OK\t<file_count>` directly from the primary manifest verifier pass while preserving all signature, shape, and fork-mode content checks. | `current change` for #2734; `scripts/integrity/check-integrity.sh`; `test_check_integrity.py` passed. | No implementation work remains in this procedural guide; fork and integrity boundaries are unchanged. |
| 2026-10-21 | implemented | Clarified that optional accepted-entitlement storage follows an unchanged packaged issuer/binding verifier and cannot renew a Trial or make transport a fork authority. | `current change`; #2352; source and Trial-preservation tests, paired guide link to the canonical licensing seam. | Actual installation/key/Hub qualification remains separate; no fork/runtime/authority selection is inferred. |
| 2026-09-26 | implemented | Documented stable authority-neutral extension facades as a supported downstream seam while preserving the framework-surface lock and Core import prohibition. | `current change`; package assurance policy and checker, existing extension facades, synchronized guide translation. | Downstream distributions still own their implementations, values, and deployment evidence. |
| 2026-09-12 | implemented | Clarified that protected Cost Governance lifecycle and observation workflows are upstream delivery controls rather than downstream customization seams. | `current change`; W7 workflows, generic scope policy, protected-path and design-route checks. | Downstream forks continue to use supported package, provider, policy-data, and deployment inputs without relabeling evidence or bypassing review. |
| 2026-08-19 | implemented | Adopted the implementation ledger without reconstructing earlier provenance and aligned the guide with the machine-readable framework surface, current seam cookbook, and historical standard-set compatibility boundary. | `current change`; the sources and focused checks listed in the scope table. | No implementation work is owned by this guide; downstream distributions supply their own adapters and evidence. |
| 2026-12-27 | in-progress | Corrected the design document after the move to Rust: Rust has no container with replaceable providers; a fork uses settings, catalog files, Terraform inputs, and its own crates. | `current change`; [design](../../roadmap/fork-and-sequencing/downstream-fork-guide.md); [`framework-surface.txt`](../../../scripts/lib/framework-surface.txt) | Prove one fork end to end with the Rust version. |

| 2026-10-30 | implemented | Clarified that elastic CI runner selection is an independent operator configuration and preserves native PR approval, production source verification and deployment boundaries. | Current guide pair, workflow selectors and focused CI routing/admission tests passed. | Pool deployment and acceptance remain owned by the [deployment ledger](../deployment/deployment-resource-conventions.md), not this procedural guide. |

| 2026-11-01 | implemented | Completed upstream `Rule.target_object_type` cross-reference validation for custom `ObjectType` rules and verified all downstream fork seam recipes 5.1 through 5.17. | `current change`; `docs/roadmap/fork-and-sequencing/downstream-fork-example-vertical.md`; `services/core-control-plane/tests/rule_catalog/test_rule_target_object_type.py` (`6 passed`); `services/core-control-plane/tests/verticals/test_fork_seam_recipes.py` (`14 passed`). | Downstream-owned adapters and operational promotion receipts remain outside upstream scope. |
| 2026-11-30 | implemented | Recorded Pure-Rust workspace cutover per [ADR-0005](../../roadmap/architecture/decisions/0005-pure-rust-runtime-cutover.md); active implementation now lives in the Pure-Rust Cargo workspace (`Cargo.toml`, `crates/`, `services_rs/`, `console_rs/`, `lifecycle_rs/`, `extensions_rs/`, `tools_rs/`, `benchmarks_rs/`, `migrations/`) and pre-cutover Python files are archived read-only under `_archive/python/`. | `rust_cutover_manifest.json` (`cutover_complete: true`); `Cargo.toml` (28 crates); `fdai-xtask` (`verify`, `check-migrations`, `check-hygiene`). | None for bounded workspace cutover; live operational validation remains separately governed. |

### Remaining work

- [x] No implementation remains in this procedural guide. The machine-readable framework surface,
  focused integrity checks, seam cookbook, and tested example provide its executable evidence.
