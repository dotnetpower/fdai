# Release Hub image deployment implementation ledger

This ledger distinguishes local connected image bootstrap from publication and an accepted
installation in a different Azure subscription.

> **Not revalidated since the Rust cutover:** No record in this ledger is newer than 2026-12-08, when
> the Python implementation was removed. An `implemented` or `validated` row can describe that
> removed code. Confirm it in the Rust sources before you rely on it, then append a dated row. The
> [constitution traceability register](../../../config/constitution-traceability.json) holds the current state.

## Implementation status

### Implementation scope

| Area | State | Evidence | Notes |
|------|-------|----------|-------|
| Connected image bootstrap | implemented | `current change`; Hub image trust/stage/coordinator tests, runtime preflight/cost tests, strict mypy and Ruff | Independent public key, signed catalog and v2 component references, seven-image import/readback, exact checkout/target binding, durable request receipt and remote-host transfer. AKS and ACA are admitted; ACA requires PostgreSQL Flexible Server and retains explicitly partial cost evidence. Explicit source/offline paths remain available; no in-place channel upgrade or Hub teardown. |
| Subscription request intake and operator view | implemented | `current change`; `lifecycle/release-hub/tests/test_deployment_requests.py`: 55 initial cases passed; isolated PostgreSQL storage/migration: 2 passed; offset boundary: 2 passed; Release Hub UI: 29 passed, affected follow-up: 10 passed; typecheck/build/strict mypy/Ruff passed; synthetic actual-browser filter, pagination, error/race and 1440/993/390 checks passed | Self-reported request metadata only, with private listing. Explicit Release schema 1-to-2 expansion preserves catalog bytes. Request quota, body/concurrency bounds and authentication separation are tested. Pagination can reach the entire 100,000-record retention bound. |
| Installation reports without a serial | implemented | `current change`; `lifecycle_rs/release-hub/src/installation_reports.rs`, `scripts/deployment/azure/tests/test-installation-report.sh`, `lifecycle_rs/release-hub/ui/src/installation-reports.tsx` | Unverified self-reports in their own Blob or file. On by default, announced in the plan, and turned off with `--installation-report off`. No production Hub or Azure run has used it yet. |
| Status code with the release list request | implemented | `current change`; `test-update-console-azure.sh` (8b), `installation_reports_tests.rs`, `standalone.spec.ts`; the Log Analytics path was read on one private installation | The Console part ships with the next version, so the first update to it sends `UNREAD`. No update has sent a real code to the production Hub yet. AKS reading is untested on a cluster. |
| Live publication and installation acceptance | not-started | No live operation performed in this change | Requires separately authorized Hub rollout, a compatible signed Release, registry access and terminal installation evidence. |

### Implementation history

| Date | State | Change | Evidence | Remaining |
|------|-------|--------|----------|-----------|
| 2026-10-25 | in-progress | Defined the ordinary clone image path and a separate self-reported subscription request boundary while preserving explicit source and offline paths. | `current change`; [design and critique](../../roadmap/deployment/hub-image-deployment.md#design-critique-and-revised-boundary) | Complete focused implementation checks and retain live acceptance separately. |
| 2026-10-25 | implemented | Added bounded request intake, transactional idempotency and private subscription-filtered operator pagination without modifying catalog publication or lifecycle authority. | `current change`; 55 request cases, 29 UI cases, typecheck/build/Ruff and synthetic actual-browser checks passed; shared authentication/migration/startup logical batch: 144 passed, 79 PostgreSQL prerequisite skips. | Finish connected deployment integration; live Hub rollout, isolated PostgreSQL qualification and another-subscription installation acceptance remain separate. |
| 2026-10-25 | implemented | Verified actual request persistence, exact retry/conflict, reconnect and schema expansion against isolated PostgreSQL 5433; aligned pagination with the full retention bound. | `current change`; 2 PostgreSQL cases and 2 offset boundary cases passed; affected UI selection: 10 passed; typecheck/build/strict mypy/Ruff passed. Existing private-state CLI regression passed with checkout-external temporary state. | Live Hub rollout and another-subscription installation acceptance remain separately authorized operational work. |
| 2026-10-25 | implemented | Connected ordinary clone deployment to signed Hub images through the existing Foundation/application coordinator, with immutable source/target selection, no build fallback and explicit self-reported request recording. | `current change`; final combined root-runner validation: 119 passed, including isolated PostgreSQL cases; final source/wrapper/productization preservation: 92 passed; CLI mypy on 11 modules and new Hub source/tests Ruff passed. Native TCTX's missing-dependency zero-test result was not accepted; validation used the existing compatible Python 3.13 environment. | Publish/roll out only under separate authorization, then retain actual another-subscription deployment acceptance. Existing parser lint findings remain unchanged. |
| 2026-11-04 | implemented | Preserved verified `stencil` and `fdai.stencil-feature-flags.v1` metadata in `hub_image_trust.verify_export` and strengthened `lifecycle_release._validate_release_stencil` across `panel:*`/`job:*`/`addon:*` recall tokens, `feature_flags_digest`, and workload/job/addon locked-core invariants. | `current change`; `packages/deployment-cli/src/fdai_deployment_cli/{hub_image_trust.py,lifecycle_release.py}`, `lifecycle/release-hub/tests/test_stencils.py`, `packages/deployment-cli/tests/test_hub_image_trust.py`; focused pytest (`85 passed`). | Live Hub rollout and another-subscription installation acceptance remain separately authorized operational work. |
| 2026-11-04 | implemented | Extended `lifecycle_release._validate_release_stencil` to validate optional fail-closed `stencil.feature_flags` (`fdai.stencil-feature-flags.v1`), `disabled_panel_ids`, and `disabled_loops` while enforcing locked safety-core panel and loop invariants. | `current change`; `packages/deployment-cli/src/fdai_deployment_cli/lifecycle_release.py`, `lifecycle/release-hub/tests/test_stencils.py`; focused pytest passed. | Live Hub rollout and another-subscription installation acceptance remain separately authorized operational work. |
| 2026-11-02 | implemented | Extended `hub_image_trust.verify_export` and `lifecycle_release.parse_lifecycle_release_manifest` to accept signed `stencil` blueprint metadata in `fdai.application-release.v2` manifests so Stencil-scoped component subsets (such as `lite-observe-alert` with `core-control-plane`, `operator-service`, and `pgvector`) pass Hub export verification while unscoped releases still require all seven components. | `current change`; `packages/deployment-cli/src/fdai_deployment_cli/{lifecycle_release.py,hub_image_trust.py}`, `lifecycle/release-hub/tests/test_stencils.py`; `pytest -q packages/deployment-cli/tests/test_lifecycle_release.py lifecycle/release-hub/tests/test_stencils.py` (`60 passed`). | Live Hub rollout and another-subscription installation acceptance remain separately authorized operational work. |
| 2026-11-09 | implemented | Added ACA to connected signed-image preparation through the shared coordinator, with fail-closed regional evidence, target-drift checks and an explicit unpriced partial cost result. | `current change`; `hub_image_deploy.py`, `source_deploy.py`, `source_azure.py`, `aks_preflight.py`, `deployment_cost.py` and focused tests. | Live ACA acceptance remains separately authorized; keyless ACA remains observation-only. |
| 2026-11-30 | in-progress | Recorded Pure-Rust workspace cutover per [ADR-0005](../../roadmap/architecture/decisions/0005-pure-rust-runtime-cutover.md); active implementation now lives in the Pure-Rust Cargo workspace (`Cargo.toml`, `crates/`, `services_rs/`, `console_rs/`, `lifecycle_rs/`, `extensions_rs/`, `tools_rs/`, `benchmarks_rs/`, `migrations/`) and pre-cutover Python files are archived read-only under `_archive/python/`. | `rust_cutover_manifest.json` (`cutover_complete: true`); `Cargo.toml` (28 crates); `fdai-xtask` (`verify`, `check-migrations`, `check-hygiene`). | Complete the open verification or operational items below under the Pure-Rust workspace. |
| 2026-12-28 | implemented | Installers and updaters report the subscription ID, version, region, and operation to the Release Hub, and the Hub lists every reporting environment. | `current change`; Release Hub, Lifecycle Hub, and CLI Rust tests, the Azure script suites, and both browser specs passed. | Roll out the Hub image, then confirm one real installation and one update in the list. |

### Remaining work

- [x] Record passing focused deployment, request-store/authentication, isolated PostgreSQL and UI
  checks for the current implementation in the scope and history above.
- [ ] Under separate publication/deployment authorization, roll out the Hub and CLI builds,
  publish a compatible signed Release and verify its image registry availability.
- [ ] After a Hub rollout, confirm that a real installation and a real update without a serial appear under
  **Installed environments**.
- [ ] Retain terminal health and second zero-change-plan evidence for a Hub-image installation
  in another selected Azure subscription, and independently observe its request in Release Hub.
- [ ] Retain terminal health and second zero-change-plan evidence for ACA before reporting ACA
  operational acceptance; local implementation evidence alone is insufficient.
- [ ] Implement separately reviewed in-place catalog/channel upgrades and Hub teardown before
  advertising either capability for this bootstrap.

## Focused validation

The commands below preserve the executed selectors; `python` denotes the selected existing
Python 3.13 environment, and private temporary-directory arguments are omitted. No live Hub,
Azure or registry operation was performed.

```bash
# Passed: 119 tests, including isolated PostgreSQL request storage/migration.
python3 scripts/automation/with-local-test-database.py python -m pytest -q --no-cov \
  packages/deployment-cli/tests/test_hub_image_deployment.py \
  packages/deployment-cli/tests/test_hub_image_orchestration.py \
  packages/deployment-cli/tests/test_hub_image_transport.py \
  lifecycle/release-hub/tests/test_deployment_requests.py

# Passed: 92 existing source, wrapper and productization contract tests.
python -m pytest -q --no-cov \
  packages/deployment-cli/tests/test_source_azure.py \
  tests/integration/scripts/test_contributor_deployment.py \
  tests/integration/scripts/test_deployment_cli_productization.py \
  tests/integration/scripts/test_signing_key_check.py::test_package_role_hints_name_the_kit_builder_not_the_retired_wrapper_option

# Passed: 29 initial UI tests; affected pagination follow-up: 10 tests.
npm --prefix lifecycle/release-hub/ui test
npm --prefix lifecycle/release-hub/ui run typecheck
npm --prefix lifecycle/release-hub/ui run build
```

Type checking passed for the five changed Hub source modules and eleven CLI modules. New Hub
source/tests and the final shared fixture passed Ruff. The modified application parser retains
the same two pre-existing Ruff findings as `HEAD`: `RUF009` for its `SchemaRange` default and
`TRY004` in `_workload`; this change does not claim a clean repository-wide lint run.

The commit preflight identified six format-only changes and a missing locked PyYAML dependency
in the isolated worktree environment. Restoring that checkout's frozen development environment
resolved the dependency failure. Formatting preserved all six Python ASTs, and the final native
TCTX run passed 153 Hub/source/wrapper/productization cases with no skips. Unchanged request/API
and PostgreSQL evidence above remains reusable. The staged owning-document impact, design-route,
translation and implementation-ledger checks also passed.

The authorized delivery preflight then exposed three task-caused size-limit regressions.
The new Hub selection, host preparation and final metadata wiring were extracted into existing
Hub/input helpers without changing source/offline behavior or raising debt caps. The actual LOC
gate passed with `cli.py` at 798 lines, application coordinator at its 978-line baseline and
managed host at 4608 lines below its 4609-line baseline. The bounded host/application/input
regression command below passed 268 cases; a final native CLI/source/wrapper/help selection
passed 120 cases. Changed source strict typing, Ruff lint and formatting passed.

```bash
PYTHONPATH=packages/deployment-cli/tests .venv/bin/python -m pytest -c pyproject.toml -q --no-cov \
  packages/deployment-cli/tests/test_hub_image_{inputs,deployment,transport,orchestration}.py \
  packages/deployment-cli/tests/test_standalone_application{,_input_recovery,_completion}.py \
  packages/deployment-cli/tests/test_standalone_host{,_backend,_residual}.py \
  packages/deployment-cli/tests/test_source_{tree_copy,cli_installation}.py
```

The official behavior-seed generator refreshed only two instruction-source blob pins and their
source-manifest hashes; seed identities and prose stayed unchanged. Its equality check verified
all 13 seeds, and the focused seed test passed 16 cases. Delivery is tracked in #2493; publication
and live installation remain outside that issue's implementation scope.
