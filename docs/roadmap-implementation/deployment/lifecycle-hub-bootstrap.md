# Lifecycle Hub Bootstrap implementation ledger

This ledger tracks the local first-installation entry surface under #2711.
The [owner](../../roadmap/deployment/lifecycle-hub-bootstrap.md) defines behavior;
broader managed installation and Azure evidence remain with #1824 and #2181.

## Implementation status

### Implementation scope

| Area | State | Evidence | Notes |
|------|-------|----------|-------|
| Loopback setup session and launcher | implemented | `lifecycle/hub/src/fdai_lifecycle_hub/setup_api.py`, `setup_start.py`; focused commands below | Starts without PostgreSQL; kernel lock, exact one-use random-token exchange, same-site session, exact Host/Origin, bounded strict JSON, fresh executor heartbeat and owned-process cleanup. The launcher privately binds trusted Release bytes, region and cost ceiling. |
| Customer-side deployment executor | implemented | `packages/deployment-cli/src/fdai_deployment_cli/bootstrap_*.py`, `aks_preflight.py`, `deployment_cost.py`, `source_azure.py`; focused commands below | Existing deployment engine and exact decisions; no Azure credentials or Terraform execution in the Hub HTTP process. Guided requests bind the reviewed subscription and only the AKS or ACA runtime choice. Runtime preflight rejects target drift. |
| Packaged bilingual setup surface | implemented | `lifecycle/hub/src/fdai_lifecycle_hub/setup_ui/`; `bootstrap.spec.ts`, `bootstrap-session.integration.spec.ts`; actual-route browser checks | The operator selects the target subscription, runtime, region and database; signed images, cost ceiling and approval mode remain read-only. EN/KO desktop, constrained and mobile geometry, keyboard focus, evidence states, recovery guidance and one real Python session exchange are covered. No live ACA installation is claimed. |
| Private network without a public IP | in-progress | `lifecycle_rs/hub/src/hub_bootstrap_egress.rs`, `hub_bootstrap_hub_discovery.rs`, `hub_bootstrap_network_test.rs` and their `_tests.rs` files; `setup_ui/`; `scripts/deployment/azure/check-network-egress.sh`, `lib/network-egress.sh`; focused commands below | Every non-public Console or Hub installation gets internal ingress and an explicit outbound path (`udr` or `nat`). The read-only check runs in preflight, and a `udr` deployment without a passing live test for the same inputs needs an explicit acknowledgment that is audited. The test is recommended and the Dry Run is optional. Local tests use fake deploy scripts; live Azure evidence is separate. |
| Target subscription selection | implemented | `lifecycle_rs/hub/src/hub_bootstrap_accounts.rs`; `hub_bootstrap_network_test_tests.rs`; `setup_ui/`; `bootstrap.spec.ts` | The list has the enabled subscriptions of the same identity and tenant (`az account list`, read-only). The server rejects an ID outside the list, applies the choice to every check, name and plan value, and clears earlier results on a change. A retained plan keeps its subscription. |
| Application secrets in Key Vault and read scope | in-progress | `scripts/deployment/azure/lib/key-vault.sh` and the four scripts that source it; `lifecycle_rs/hub/src/hub_bootstrap_observe.rs`; `setup_ui/`; `tests/test-key-vault.sh`, `test-enterprise-topology.sh`, `test-migrate-db-to-managed.sh`, `test-update-console-azure.sh` | Every Console installation creates one vault, grants each identity its own secrets, and stores only references in ACA and AKS. Purge protection is off by default and a deleted vault of the same resource group and region is recovered. Installations without a vault keep working. Step 2 selects where Core gets read roles, also several subscriptions and single resource groups from a list (`hub_bootstrap_observe_options.rs`), and starts from the scope of an existing ACA installation. A real installation with such a selection has not run yet. |
| AI model for chat | in-progress | `scripts/deployment/azure/deploy-console-azure.sh`; `lifecycle_rs/hub/src/hub_bootstrap_ai_model.rs`; `setup_ui/`; `tests/test-openai-binding.sh`, `bootstrap.spec.ts` | Step 2 selects whether the installation may create an Azure OpenAI account with one chat model when the subscription has none. The default is yes. Tests use a simulated Azure CLI. |
| Installed-wheel startup | implemented | Local Hub 0.1.1, CLI 0.1.2 and service-contracts 0.1.0 wheels built and installed with the declared dependencies | Started outside a checkout, with Runtime/Hub database bindings unset; `/setup` returned 200 and unauthenticated status returned 401. Wheel includes all three setup assets. |
| Published packages and live Azure acceptance | deferred | #2711, #2181 | Neither package publication nor a customer installation is authorized by local implementation. |

### Implementation history

| Date | State | Change | Evidence | Remaining |
|------|-------|--------|----------|-----------|
| 2026-10-31 | in-progress | Added the reviewed Bootstrap design, isolated local session and customer-side executor boundary. | Current change: owner and task-owned source/test paths above; #2711. | Complete focused integration, package and browser checks; preserve separate live qualification. |
| 2026-10-31 | implemented | Completed local Bootstrap startup, explicit first-install decisions, private execution/recovery and bilingual packaged UI. Fixed fragment-only session activation and cleanup of executor descendants. | Current change: task-owned modules and focused commands below; wheel installation outside a checkout; actual Python-served browser measurements. | Publish only with separate authorization; retain exact installed Azure evidence and existing managed-enrollment prerequisites. |
| 2026-10-31 | implemented | Hardened the publication candidate without increasing structural debt or design-context budgets: kept Bootstrap details in its focused owner and extracted injected application review preparation. | Current change: `bootstrap_approval.py`, `standalone_application.py`, `test_standalone_approval.py`; Bootstrap executor and standalone approval selection: 47 passed; strict mypy and Ruff passed; application module reduced to 977 lines against its 978-line baseline. | Complete exact-head delivery checks; retain separate actual Azure acceptance and PyPI publication preparation evidence. |
| 2026-10-31 | implemented | Replaced an inert private-key upload marker fixture with an equivalent runtime-assembled value and retained only its exact historical secret-scan fingerprint. No cryptographic secret or broad scanning exemption was introduced. | Current change: `bootstrap.spec.ts`, `.gitleaksignore`; CI run 41088320628 attempt 1, exact failed gitleaks job 124175454758; pinned local scanner reproduced one finding before repair and no findings after repair; private/oversized key upload browser case: 1 passed. | Complete one bounded corrected publication attempt; actual Azure acceptance remains separate. |
| 2026-10-31 | implemented | Bound current-release offline-kit fixtures and version-output assertions to the package version instead of a stale patch-version literal. Production version, signature and channel verification remain unchanged. | Current change: `test_offline_prepare.py`, `test_artifacts_cli.py`, `test_cli_help_hardening.py`, `test_deployment_cli_productization.py`; CI run 41089943179 attempt 1 regression jobs 124182029199 and 124182029136; three smallest local reproducers failed before repair, then the five owning test files passed 295 tests without skips. | Verify the new exact head in CI; retain separate actual Azure acceptance and publication-owner prerequisites. |
| 2026-10-31 | implemented | Kept secret-scan SARIF upload working when a pool checkout is outside the runner home by binding HOME only for the existing pinned scan action. Scanning, reports, source guards and permissions remain enabled and unchanged. | Current change: `.github/workflows/ci.yml`, runner-layout regression in `test_check_ci_contracts.py`; CI run 41093268575 attempt 1, job 124192704499 reported no leaks before its artifact-root failure; the pool pre-fix reproducer failed, then the owning CI-contract and Constitution files passed 158 tests; CI/source-guard and Constitution checkers passed. | Verify the exact repaired CI head without disabling artifact evidence; actual Azure acceptance remains separate. |
| 2026-10-31 | implemented | Isolated Git global configuration from the action's report-scoped HOME so a checkout-provided `.gitconfig` is never treated as runner configuration. | Current change: step-scoped `GIT_CONFIG_GLOBAL=/dev/null` and the owning runner-layout assertion in `test_check_ci_contracts.py`; no token, source-guard or artifact-upload permission changed. | Verify the exact final CI revision and retain actual Azure acceptance as a separate outcome. |
| 2026-10-31 | implemented | Integrated newly protected main revisions after exact CI admission rejected a stale PR merge-object binding; preserved the admission guard and improved launcher-test startup diagnostics. | Current change follows normal merge of protected `145c31549a` and `b9ad92b5d3`; CI run 41096685276 attempt 1, job 124204451962 denied the old merge binding. The actual repository interpreter passed 568 owning tests with one existing Starlette/AnyIO warning; a native-daemon startup failure was not counted as green. | Publish the synchronized exact candidate and await protected CI; actual Azure acceptance and PyPI owner preparation remain separate. |
| 2026-11-01 | validated | Published `fdai-service-contracts==0.1.0`, `fdai-deployment-cli==0.1.2`, and `fdai-lifecycle-hub==0.1.1` to PyPI and completed a full 15-stage live Azure Bootstrap installation (`westus3`, workload `fdaiboot`) with multi-tenant/device-code sign-in, WSL browser bridge, 15-stage progress UI, continuous non-destructive checkpoint execution, `source-receiver.pyz` canonical helper packaging, initial-inventory retry progression, and verified HTTPS Console readiness. | Commit `0f402e7def`; `lifecycle/hub/src/fdai_lifecycle_hub/{cli,setup_api,setup_start}.py`, `setup_ui/*`, `packages/deployment-cli/src/fdai_deployment_cli/{bootstrap_*,source_receiver,standalone_aks_inventory,standalone_application_completion}.py`, `infra/main.tf`; 158 focused Python tests and 16 Playwright browser tests passed; live terminal receipt `8cd10b5048b24a15633af6f517b62a4628e5167dc7390976bc3eb44ed6f5bcb5` and Console publication receipt `7dcb81796eec29b15df59aaf2bd6ab3327c50ad246ec28f5ca13413e0e4b8db2`. | Retain existing managed-enrollment prerequisites for post-install lifecycle operations. |
| 2026-11-01 | validated | Refined the Bootstrap setup screen into a minimal wizard sheet with operator account and required-permission verification disclosure, explicit `AKS` vs `ACA` (`runtime_platform`) and `database_placement` selection, compact connection/target summary in active and ready phases, 15-stage start/end/duration telemetry, and parallelized preflight, RP inspection, Bastion SSH multiplexing, source transfer, ACR image builds/readback, Console pre-warming, and Terraform output/session caching. | `current change`; `lifecycle/hub/src/fdai_lifecycle_hub/setup_api.py`, `setup_ui/{index.html,setup.css,setup.js}`, `packages/deployment-cli/src/fdai_deployment_cli/{aks_preflight,azure_retail_prices,bootstrap_*,source_application_inputs,source_image_stage,source_input,source_snapshot,standalone_host_rebind,standalone_planned_outputs,standalone_remote_prepare,standalone_terraform_environment}.py`, `scripts/deployment/azure/{genesis_bastion,genesis_private_execution,genesis_vm_sku_preflight,publish-console.sh,resource_provider_reconcile}.py`; 387 focused Python tests and 17 Playwright browser tests (`bootstrap.spec.ts`) passed; full 15-stage live Azure run reduced from `124m 48s` (`00:00:43~03:54:03`) to `67m 45s` (`11:54:44~13:16:40` clean cold install) and `6m 20s` (`13:34:06~13:40:26` 15-stage convergence run). | Retain existing managed-enrollment prerequisites for post-install lifecycle operations. |
| 2026-11-09 | implemented | Reduced the guided browser decision to AKS or ACA, moved trust, region and cost inputs to launcher-bound read-only defaults, completed the connected ACA preflight and cost routing, and ran 15 critique/hardening rounds until no Medium-or-higher local finding remained. Removed the fixed loopback session marker after real-browser validation proved that it bypassed the random one-time launcher token. | `current change`; Bootstrap and deployment CLI source/test paths in the scope table; focused Python, browser, Ruff, mypy, documentation, localization and structure commands below. | Retain separately authorized live ACA acceptance. Keyless ACA remains observation-only until its Trial bindings are implemented. |
| 2026-11-30 | in-progress | Recorded Pure-Rust workspace cutover per [ADR-0005](../../roadmap/architecture/decisions/0005-pure-rust-runtime-cutover.md); active implementation now lives in the Pure-Rust Cargo workspace (`Cargo.toml`, `crates/`, `services_rs/`, `console_rs/`, `lifecycle_rs/`, `extensions_rs/`, `tools_rs/`, `benchmarks_rs/`, `migrations/`) and pre-cutover Python files are archived read-only under `_archive/python/`. | `rust_cutover_manifest.json` (`cutover_complete: true`); `Cargo.toml` (28 crates); `fdai-xtask` (`verify`, `check-migrations`, `check-hygiene`). | Complete the open verification or operational items below under the Pure-Rust workspace. |
| 2026-12-24 | in-progress | Added the outbound path for private installations, its preflight check, the confirmed network test before the Dry Run, the hub peering handoff and the matching English and Korean setup screens. A resume can no longer switch a public plan to a private profile, because that change needs a reviewed outbound path. | Current change: the private network row above; `cargo test --offline -p fdai-hub`: 205 passed; Hub UI unit tests: 245 passed; three new browser cases passed. Seven older cases in `bootstrap.spec.ts` fail with and without this change. | Record a live `udr` installation across two subscriptions with independent readback that no public IP exists; repair the seven older browser cases. |
| 2026-12-24 | implemented | Added the target subscription choice in Step 2. Previously the setup screen always sent the active Azure CLI subscription. | Current change: the subscription row above; `cargo test --offline -p fdai-hub`: 210 passed; one new browser case passed. | Record a live installation into a subscription that is not the Azure CLI default. |
| 2026-12-24 | in-progress | Added the private installation procedure to the customer guide (English and Korean). `fdai-hub start` now stops on an unknown option, because an ignored `--network-mode` typo started setup in the public mode. | Current change: `docs/user-guide/lifecycle-hub-get-started{,-ko}.md`; `lifecycle_rs/hub/tests/start_options.rs`: 1 passed; the documented `udr` and `nat` start commands ran locally, and Azure validated the VM command without creating it. | Follow the published guide end to end over VPN. |
| 2026-12-24 | in-progress | Step 2 now finds the hub VNet and the next hop with a read-only Azure Resource Graph search, and `fdai-hub start --egress-mode udr` can leave both values for Step 2. The server still refuses a plan without them. | Current change: `lifecycle_rs/hub/src/hub_bootstrap_hub_discovery.rs` and its tests; `cargo test --offline -p fdai-hub`: 222 passed; Hub UI unit tests: 246 passed; two new browser cases passed. A local Hub read two real subscriptions, offered the one HA ports load balancer and left out an internal load balancer without that rule. | Record a search with an Azure Firewall hub and with an account that has no Reader role. |
| 2026-12-25 | in-progress | Added Key Vault as the default store for application secrets, the read scope choice in Step 2, and the vault, identities, Entra ID and edition in the architecture diagram. Fixed AKS manifests that a client dry run wrote into the `default` namespace; the mocks had accepted them. | Current change: the Key Vault row above; `cargo test --offline -p fdai-hub`: 233 passed; Hub UI unit tests: 258 passed; the affected script suites passed. A temporary Azure lab showed private vault writes, ACA references and rejection of a missing secret, AKS mounts and a changed value, self-hosted PostgreSQL with a rerun and a recovery from its data volume, and a deleted vault recovered with its secrets. | Record a complete live installation on ACA and on AKS with this version. |
| 2026-12-25 | in-progress | The setup wizard connects a signed-in workstation account in one click, collapses optional settings, shows the network test step by step, keeps the Dry Run result on screen while the live plan is confirmed, marks the Entra app permission as a reference item, and shows phases and stages as one list. | Current change: `setup_ui/`, `hub_bootstrap_network_test.rs`, `hub_bootstrap_accounts.rs`, `lib/network-egress.sh`; `cargo test --offline -p fdai-hub`: 240 passed; Hub UI unit tests: 260 passed; two new browser cases passed and the same seven older cases fail with and without this change; all 13 Azure script suites passed. | Record a network test and a live installation with this version against Azure. |
| 2026-12-28 | in-progress | Step 3 shows the recommended network test, the optional Dry Run and the deployment on one screen. An operator can skip both, a `udr` deployment without a passed test needs an audited acknowledgment, a finished Dry Run stays on screen, and an expired plan can be made again from the same values. | Current change: `setup_ui/`, `hub_bootstrap_dry_run.rs`, `hub_bootstrap_egress.rs`, `hub_bootstrap_network_test.rs`; `hub_bootstrap_network_test_tests.rs`, `bootstrap.spec.ts`. Local tests only. | Run the new Step 3 against Azure, and redesign the running, failed and completed screens. |

Focused checks from the task-owned checkout:

```bash
python -m pytest -q lifecycle/hub/tests/test_setup_api.py \
  lifecycle/hub/tests/test_setup_start.py lifecycle/hub/tests/test_cli.py \
  lifecycle/hub/tests/test_no_azure_credentials.py
# 56 passed; one existing Starlette/AnyIO deprecation warning.

python -m pytest -c pyproject.toml -q --no-cov \
  packages/deployment-cli/tests/test_bootstrap_channel.py \
  packages/deployment-cli/tests/test_bootstrap_executor.py \
  packages/deployment-cli/tests/test_bootstrap_support.py \
  packages/deployment-cli/tests/test_bootstrap_worker.py \
  packages/deployment-cli/tests/test_standalone_approval.py \
  packages/deployment-cli/tests/test_source_azure.py \
  packages/deployment-cli/tests/test_hub_image_orchestration.py \
  tests/integration/scripts/test_genesis_approval.py \
  tests/integration/scripts/test_genesis_runner_image_sku_selection.py
# 228 passed; no live Azure effects.

node lifecycle/hub/ui/node_modules/@playwright/test/cli.js test \
  --config=lifecycle/hub/ui/tests/browser/bootstrap.config.ts
# 16 synthetic cases passed; Python-session integration also passed separately.
```

Private network checks from the repository root:

```bash
cargo test --offline -p fdai-hub
# 205 passed; the channel list of the shell probe is compared with the firewall whitelist.

cd lifecycle_rs/hub/ui && npm run typecheck && npm test
npx playwright test --config tests/browser/bootstrap.config.ts
```

The Python checks used the existing complete development interpreter, not a dependency-incomplete
TCTX daemon result. A failed conftest import reported as zero executed tests was not accepted as a
pass. Ruff and strict mypy passed for the new source. Browser screenshots were reviewed against
the production Python-served route with explicit synthetic setup/review/failure data, not a live
installation. These checks do not claim a complete accessibility certification or a 50-item UX score.
Final diff review removed an unrequested Hub deployment-request opt-out. The existing minimal
self-reported intake remains unchanged; the owning Bootstrap executor, source and Hub-image
orchestration selection passed 73 tests after that correction. Unchanged evidence above was reused.
Older support Releases without the approval adapter remain explicit compatibility blockers.
An installed-wheel restart check exposed Uvicorn signal re-raising before launcher cleanup.
The launcher now retains its shutdown handler until its executor is reaped. The focused
`python -m pytest -q lifecycle/hub/tests/test_setup_start.py` regression passed 9 tests,
including actual SIGTERM delivery, not only mocked process termination.

### Remaining work

- [x] Record focused executor, HTTP boundary, restart and approval tests with zero unexpected skips;
  the commands above passed.
- [x] Verify wheel contents and installed startup without a checkout, Runtime or Hub PostgreSQL;
  the installed Hub served the packaged UI and kept status authentication closed.
- [x] Record actual Python-served desktop, constrained and mobile EN/KO setup/review/failure scenarios;
  document width equaled viewport width at 1440, 993 and 390 pixels.
- [x] Reduce guided browser input to AKS or ACA and retain exact launcher trust, target, cost,
  failure recovery, keyboard, localization and one-time session-token checks in focused tests.
- [ ] Verify a live `udr` installation with the hub in another subscription: every required channel passes the
  network test, the Console answers over the hub VPN, and readback finds no public IP address.
- [ ] Publish approved package versions only under separate publication authorization, and verify an exact
  customer installation with independent application readback before claiming operational readiness.
