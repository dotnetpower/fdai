---
name: vscode-profile-onboarding
description: "Configure, validate, troubleshoot, or explain the shared FDAI VS Code Profile and local servers. Use for VS Code setup, Profiles, extensions, WSL remote settings, Azure CLI login or tenant/subscription drift, editor slowness, Playwright tests, browser tools, screenshots, frontend visual validation, browser-tool slowness, onboarding, importing fdai.code-profile, or starting, restarting, and checking the Console, design mock server, backend, local servers, or full stack."
argument-hint: "Set up or diagnose the FDAI VS Code Profile"
---

# FDAI VS Code Profile Onboarding

Use the repository artifacts as the source of truth. Do not reconstruct the profile from a
maintainer's local VS Code state.

## Source of truth

- [../../../.vscode/fdai.code-profile](../../../.vscode/fdai.code-profile) contains portable
  profile settings and extensions.
- [../../../.vscode/extensions.json](../../../.vscode/extensions.json) is the canonical extension
  recommendation and unwanted-extension list.
- [../../../.vscode/fdai.machine-settings.json](../../../.vscode/fdai.machine-settings.json)
  contains path-free WSL remote machine settings that VS Code Profile sync does not carry.
- [../../../DEVELOPING.md](../../../DEVELOPING.md#2-vs-code-profile-and-tasks-recommended) is the human
  onboarding checklist.

## Procedure

1. Detect whether the current window is local, SSH, a dev container, or WSL. Use `code --status`
   when available. Never infer the remote type only from the host OS.
2. Compare the extensions in `.vscode/fdai.code-profile` with `.vscode/extensions.json` by hand. The
   script that did this was removed on 2026-12-08. Stop on artifact drift; do not improvise a
   different extension list.
3. If the window is WSL, merge `.vscode/fdai.machine-settings.json` into the remote machine settings
   with a structured JSONC-aware editor. Preserve unrelated settings and comments.
4. Ask the collaborator to run `Profiles: Import Profile`, select
   `.vscode/fdai.code-profile`, review the Settings and Extensions sections, and create or replace
   `FDAI`. Profile import is a user-visible VS Code action; do not edit VS Code profile databases.
5. Ask the collaborator to switch with `Profiles: Switch Profile`, select `FDAI`, and reopen this
   repository in WSL when WSL is the development target.
6. Verify the active profile from the title bar or Manage-button badge. Confirm that HashiCorp
   Terraform is active and Microsoft Terraform is not installed in this profile.
7. In WSL, compare the remote machine settings with the template and report any remaining gap.

## Local server start requests

### Pure-Rust Console v1 and Release Hub quick start

After the Pure-Rust cutover, standalone and full-stack local launches use the Cargo workspace
(`Cargo.toml`) and `Makefile` (defaulting to `--locked` so fresh clones fetch pinned crates once):

- **Console Web (Pure-Rust Console v1)**: `make console-v1-up` or VS Code task
  `console-v1: serve (5290)` -> `http://127.0.0.1:5290` (check: `cargo run --locked -p fdai-console-v1 -- --check`
  and `GET http://127.0.0.1:5290/api/v1/meta`). Starts cleanly without Python, Node.js, or Azure
  login; binds loopback PostgreSQL automatically when `FDAI_DATABASE_URL` or `.fdai/local-runtime.env`
  is present.
- **Release Hub (Pure-Rust + pre-built UI)**: `make release-hub-up` or VS Code task
  `release-hub: serve (8022)` -> `http://127.0.0.1:8022` serving `lifecycle_rs/release-hub/ui/dist`
  (check: `cargo run --locked -p fdai-release-hub -- --check`, `GET /healthz`, `GET /auth/config`).
- **Lifecycle Hub (Pure-Rust + pre-built UI)**: `make lifecycle-hub-up` or VS Code task
  `lifecycle-hub: serve (8021)` -> `http://127.0.0.1:8021` serving `lifecycle_rs/hub/ui/dist`.
- **Complete 9-service Pure-Rust stack**: `make rust-fullstack-up` (`deploy_rs/start-fullstack-rust.sh`)
  or VS Code task `fullstack: start Pure-Rust stack`; stop with `make rust-fullstack-down`.
- **Optional Docker data stack**: `make dev-up` starts loopback PostgreSQL (`5432`/`5433`),
  Redpanda (`19092`/`9644`), and ClamAV (`3310`).

### Identity, reuse, and safety rules

- Treat the Azure CLI login, default subscription, tenant, `AZURE_CONFIG_DIR`, and
  `console/.env.local` as operator-owned inputs. A start, restart, or recovery request does not
  authorize `az login`, `az logout`, `az account set`, profile replacement, or rewriting MSAL
  tenant, client, and scope settings to make startup pass. Such changes require an explicit
  request for that exact reconfiguration. If CLI identity, browser settings, and retained runtime
  scope disagree, report the mismatch and stop; never restore an older generated runtime scope
  over a newer operator login or select replacement app registrations automatically. Generated
  `.fdai/local-*.env` files are derived state, not authority to change those inputs. Verify that
  diagnostics leave the selected CLI context and user-owned Console environment unchanged.
- Launch long-running local services through the committed VS Code tasks or launch configurations,
  never through a persistent `run_in_terminal` session. Copilot monitors its own persistent
  terminals for input and can inject a noisy input-needed notification into later chat turns when
  a healthy service continuously emits logs. The task
  `fullstack: start Pure-Rust stack` builds the services, starts them in the background, waits for
  each health address, and fails when one does not answer. It first stops every service that it
  started before, also when you select only some modules. Close any earlier agent-owned service
  terminal after its process has been replaced by the task-owned process.
- For a background task with a readiness problem matcher, treat the task tool's ready return as the
  terminal result. Do not call `get_task_output`, wait for process exit, or retry the task after its
  ready event; the service is intentionally long-running. If readiness is still in doubt, run one
  separate 5-second health check for the named component and act on that result immediately.
- Treat an unqualified request to start the Console, Console web, local server, servers, backend,
  or full stack as a request for the complete Pure-Rust stack. Start or verify Console web, the Core
  Control Plane, Operator Service, Document Ingestion API, Document Processing Worker, isolated
  Executor, System Knowledge Service, and both hubs. A listening frontend or partial backend set is
  not a complete start.
- Use the existing VS Code tasks or launch configurations. The task that prepared the
  database, the migrations, and the private service environments was removed on 2026-12-08. Start
  PostgreSQL, Redpanda, and ClamAV with `make dev-up`. If `.fdai/local-*.env` is missing, the
  services start without a database and show that state; report it. Do not replace the standard browser
  Entra profile with a test, fixture, ingestion-gateway, or CLI-principal profile.
- If the standard local stack is already healthy and its configuration inputs have not changed,
  reuse its processes, generated `.fdai/local-*.env` files, logs, and database records. Do not
  restart the stack or regenerate state merely to begin an investigation.
- `deploy_rs/start-fullstack-rust.sh` cannot replace one service: each run stops every service of the
  run before it. Preserve the stack unless current authorization covers a whole-stack restart,
  including its startup model probes and provider reads. Do not turn component-only permission into a
  full-stack restart.
- Keep local stack and Browser investigation local-first. Use focused local checks and retained
  local receipts for each hypothesis; do not push, watch, or rerun CI merely to test an iteration.
  Run CI once for the final locally verified commit when a merge, protected deployment, or release
  boundary requires a green pushed SHA. If the inherited main branch is red, diagnose and repair or
  synchronize that baseline once instead of cycling CI for each local hypothesis.
- If Vite exits with `FSWatcher` `ENOSPC` under WSL, measure
  `fs.inotify.max_user_watches` and active `/proc/*/fdinfo` watch entries before restarting. When
  VS Code file watchers own nearly the entire limit, do not kill editor processes or repeat the
  same failing start. For one bounded agent-owned validation run, set
  `CHOKIDAR_USEPOLLING=1` on `npm --prefix console run dev`. A persistent inotify limit
  increase remains a user or administrator machine-setting change.
- The local launcher sets `FDAI_EXECUTION_VENUE=local`; every stateful service uses the loopback
  Docker PostgreSQL DSN under its service-owned role. The Azure launcher sets
  `FDAI_EXECUTION_VENUE=deployed`; every deployed service uses its Azure Database for PostgreSQL
  DSN. Never copy a local DSN into Azure configuration or an Azure PostgreSQL DSN into the local
  interactive profile.
- For a local bug, query, or state investigation, inspect the generated local service environment
  and loopback PostgreSQL first. Confirm the local service is using its expected role, the local
  migrations are current, and the relevant local row is absent before considering remote evidence.
  Azure PostgreSQL migration or synchronization belongs to the protected deployment workflow;
  direct Azure database access is reserved for an explicitly requested live validation and never
  substitutes for checking the local reproduction.
- Treat VPN connectivity as observed state. Check the existing
  `dev-access: configure VPN on folder open` task result first. If the exact private target still
  needs diagnosis, run `tools/dev-access/scripts/doctor.sh <host[:port]>` with its configured
  non-secret endpoint. Do not report the VPN as disconnected merely because a target is private or
  a request failed; separate VPN route, DNS, TCP endpoint, authorization, and application errors.
- Start the local isolated Executor only from its committed local environment. It is a durable
  shadow consumer with no managed-resource identity, and `FDAI_ISOLATED_EXECUTOR_AUTHORITY_CUTOVER`
  remains `0`. A local cutover request is a startup failure, not a reason to inject Azure or user
  credentials.
- The design mock server on `5373` was removed on 2026-12-08. Say so when a request names it, and open
  the page under `mocks/ui/` directly.
- Before reporting success, verify Core `127.0.0.1:8014` and Pantheon readiness, Operator API
  `127.0.0.1:8010`, Document Ingestion API `127.0.0.1:8011`, Document Processing Worker
  `127.0.0.1:8012`, isolated Executor `127.0.0.1:8013`, System Knowledge Service `127.0.0.1:8016`,
  and Console web `127.0.0.1:5290`. When requested, also verify the Console SPA on
  `localhost:5273`. Do not infer backend readiness from a frontend HTTP `200` response.
- Start only the specifically named component when the user explicitly narrows the request, such as
  "frontend only" or "Operator API only".

### Learnings: reuse an explicit recovery authorization

When the operator explicitly says to proceed after the recovery targets and external effects
have been explained, record that bounded authorization and continue without asking again for
the same services, configuration, and effects. For example, approval to restore Core and its
already-described Azure identity/model startup probes covers that recovery attempt, not a new
deployment, resource mutation, promotion, or open-ended model campaign. Before acting, recheck
current state and reuse healthy components; preserve authentication, service roles, execution
mode, restart guards, and stop-on-provider-error deadlines. A "do not ask again" preference
avoids duplicate approval prompts; it is not blanket authorization for unrelated future work.
It never authorizes implicit changes to operator-owned identity inputs described above.

## Playwright and browser-tool latency

Preserve the authentication and port rules in the
[Local Console Port Contract](../../instructions/app-shape.instructions.md#local-console-port-contract-must).
Do not treat the repository Playwright runner and Copilot browser tools as one performance path.

Use the committed entry points instead of searching for a config before each run:

- Run or debug one test from the VS Code Testing sidebar. The shared profile recommends the
  Playwright extension, and its default Chrome profile is the fastest editor feedback path.
- Run `console: Playwright quick (desktop)` from **Tasks: Run Test Task** for the complete desktop
  E2E slice.
- From the repository root, run
  `npm --prefix console run test:e2e:quick -- tests/e2e/<name>.spec.ts` for one file or omit the
  file for the desktop slice. Reserve `npm --prefix console run test:e2e` for the complete desktop
  and mobile matrix.

1. Classify the slow operation:
  - CLI runner: `playwright test`, worker startup, configured projects, `webServer`, traces, or tests.
  - Browser tool: `read_page`, `run_playwright_code`, interactions, screenshots, and the following
    model round.
2. Benchmark one CLI test sequentially. Use one file or `--grep` title and one project. Add
  `DEBUG=pw:webserver` only when startup readiness is suspect. Never run timing samples in
  parallel terminals that share the same directory, port, or Playwright output.
3. For a shared page, reuse its page ID and gather navigation timing, DOM size, and required state
  in one browser call. A sub-second page with a large accessibility snapshot indicates tool
  serialization and context cost, not a slow renderer.
4. Check host pressure separately with `code --status`, `/proc/pressure/{cpu,io,memory}`, and the
  remote extension host's CPU and RSS. Identify the process that owns the Console port before
  assuming the page belongs to the current checkout.
5. Apply the narrow remedy: focused CLI tests for behavior, one batched browser call for
  authenticated or interactive state, and one targeted screenshot for visual evidence. Reload
  the VS Code window only when extension-host growth is material and active work can tolerate it.

### Browser Entra storage-state capture

The shared browser page runs inside VS Code's Electron host. Its CDP compatibility layer accepts
`Browser.setDownloadBehavior` without applying a download path, so
`page.context().storageState({ path })` can open a native **Save As** dialog instead of writing the
requested WSL path. A Blob or anchor download has the same user-visible failure mode.

- MUST NOT use `storageState({ path })`, a Blob URL, or an anchor download to export authentication
  state from a shared Browser Entra page.
- MUST NOT import `node:fs` from `run_playwright_code`; the browser tool sandbox does not expose a
  dynamic-import callback.
- The receiver that accepted this state over loopback was removed on 2026-12-08, so no approved way
  to export it exists today. Report that limit, and keep the authenticated check in the shared page.
  Do not write another receiver.
- Do not inspect or print token, cookie, or storage values. An existing state file can be supplied
  through `FDAI_E2E_STORAGE_STATE` to the isolated Playwright context. It must be ignored by Git and
  have mode `0600`.
- When authenticated evidence reaches a model-backed typed judgment boundary, do not repeatedly
  rerun the same prompt or add raw phrase heuristics for each observed response. Collect the
  distinct schema-valid intent, target, and facet shapes from bounded content-free logs, close the
  equivalent forms in one deterministic predicate with parameterized regressions, and run one
  focused browser retry. A new unmodeled shape after that retry is a contract gap to stop and
  diagnose, not permission to continue an open-ended live loop. Resume only after the exact typed
  form has a focused regression and the corrected source is published.

The isolated runner waits for Vite's `ready in` stdout marker. This avoids an unused-loopback HTTP
or dual-stack TCP readiness probe stalling before Vite starts under WSL or VPN networking. Do not
replace the stdout marker with `webServer.url` or `webServer.port` unless a clean sequential
benchmark proves the probe returns promptly in the supported environment.

Both isolated Playwright configurations atomically lease one of ten shared slots. Frontend ports
are `5274-5283`; a live E2E slot pairs them with Operator API ports `8020-8029`. The lease is shared
with Playwright workers, stale locks from exited PIDs are reclaimed, and artifacts are written
under the leased slot's output directory. Do not hard-code or randomly select another port. If all
ten slots are occupied, stop a stale test session or wait for one slot to be released.

Do not change Console behavior, Playwright timeouts, workers, or server topology merely to hide a
large browser-tool payload. Change runner configuration only when a clean sequential CLI benchmark
reproduces the delay.

## Boundaries

- A profile configures editor behavior only. It never configures Azure accounts, tenants,
  subscriptions, endpoints, credentials, App Roles, runtime mode, promotion state, or executor
  identity.
- Do not commit exported local profile storage. It contains machine paths, UUIDs, versions, and
  timestamps. Update only the portable repository artifacts.
- Do not pin extension versions in the shared profile. Marketplace resolution selects the build
  for the collaborator's OS and remote environment.
- Settings Sync does not install remote extensions into WSL, SSH, or dev-container windows. Always
  validate inside the target remote window.
- Preserve personal keybindings, themes, snippets, MCP servers, UI state, and language models.
  They are intentionally absent from the shared profile.
