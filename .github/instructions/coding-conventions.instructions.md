---
description: "Use when editing source, tests, scripts, infrastructure, policies, or catalogs. Covers safety, boundaries, testing, docs-first, and docs-after."
applyTo: "console_rs/**,crates/**,services_rs/**,lifecycle_rs/**,extensions_rs/**,tools_rs/**,tools/fdai-code-analyzer/**,services/**,packages/**,tests/integration/**,scripts/**,console/**,cli/**,infra/**,rule-catalog/**,policies/**"
---

# Coding Conventions

These rules are normative. Use RFC 2119 keywords: **MUST** / **MUST NOT** are hard gates enforced in CI; **SHOULD** is a strong default that requires a written justification in the PR description to deviate; **MAY** is optional. A PR that violates a MUST is not mergeable.

See sibling docs for [architecture](architecture.instructions.md), [generic scope](generic-scope.instructions.md), [app shape](app-shape.instructions.md), and [language](language.instructions.md). The [FDAI Constitution](../../docs/roadmap/architecture/fdai-constitution.md) is the highest design authority.

## Documentation Workflow

Design documents govern published architecture and behavior, not contract-preserving implementation details.

- **Design context**: before changing architecture, public behavior, authority, or a cross-subsystem
  contract, read route-selected design context. Local contract-preserving work may use owning tests.
- **Implementation first**: a new shadow or development-profile capability MAY land its code before
  its owning design, translation, and ledger updates. Those updates MUST land in the same PR, and the
  design critique and deferred hardening MUST finish before promotion or production use. Commit-time
  documentation gates are advisory; pre-push and CI enforce them for the whole branch.
- **Documentation updates**: update documentation when changing documented behavior, public interfaces,
  supported DI seams, operator config, or schemas; internal repairs do not require roadmap edits.
- **Bilingual docs (MUST)**: user-facing docs (root `README.md` and everything under
  `docs/**/*.md`) ship as canonical `foo.md` plus Korean `foo-ko.md`; editing either MUST update both in the same PR. New docs add both files. `fdai-xtask check-translations` requires the pair and matching `translation_source_sha`; `.github/**` stays English canonical. See the [full rules](language.instructions.md#user-facing-doc-translations--komd).
- Reflect architecture and public contracts in relevant design documents. Private helpers and internal
  module moves do not require roadmap updates.

## General

- **Bilingual (English + Korean) everywhere**: Korean is allowed in comments,
  docstrings, string values, logs, and tests. Only identifiers / filenames /
  branch names stay ASCII, and machine records (audit / events / log keys /
  config keys) SHOULD stay English for replay and correlation - see
  [language.instructions.md](language.instructions.md).
- Keep units cohesive. Split unrelated concerns when it improves ownership, testing, or safety;
  do not block a focused repair solely because an existing unit has multiple responsibilities.
- Keep modules small and single-purpose; the core engine MUST stay UI-agnostic and portable.
  Prefer files under ~400 lines and functions with a single clear responsibility.
  [`fdai-xtask`](../../tools_rs/fdai-xtask/src/lib.rs) enforces a 2,000-line limit on Rust source
  files and keeps I/O dependencies out of `crates/core/`. The earlier script gates
  ([file length](https://github.com/dotnetpower/fdai/blob/92f450e5a9aa276093335c798f5a5079013e84ec/scripts/quality/architecture/check-file-loc.sh),
  [agent imports](https://github.com/dotnetpower/fdai/blob/68d2b06b9568f35a92428a00fd1daf81e3261053/scripts/quality/architecture/check-agents-imports.sh), and
  [subsystem fan-out](https://github.com/dotnetpower/fdai/blob/92f450e5a9aa276093335c798f5a5079013e84ec/scripts/quality/architecture/check-subsystem-fanout.sh))
  were removed in the Rust cutover on 2026-12-08.
- Favor CSP-neutral abstractions (OPA for policy, Terraform for IaC) over vendor-specific APIs.
  Vendor SDK calls MUST sit behind a provider interface. **Azure is the only implemented
  target** (see [FDAI Core Principles](../copilot-instructions.md#fdai-core-principles-must));
  the interface is preserved so a future non-Azure adapter is additive, but no other adapter
  is built until it is scoped in a future phase.
- Keep environment-specific behavior configurable. Validate external deployment/runtime configuration
  before unsafe effects; internal option objects need no standalone schema or startup-wide failure.
- **Capability flags MUST separate `available`, `enabled`, and authority / `mode`.** Availability covers
  prerequisites and terms; enabled is preference; authority controls observe / simulate / execute.
- A complete user-facing capability SHOULD start enabled once available and MUST expose Settings
  state, prerequisites, and an unavailable reason. Authorized changes use concurrency plus audit
  without redeploy; env / IaC is a ceiling, not the only control. Hidden env-only flags are incomplete.
- External-transfer or billed tools, secret-backed channels, privileged mutations, previews, and test
  fakes stay unavailable until gated; then default enabled unless the owning design records why not.
- Enabling MUST NOT raise autonomy: shadow promotion, RBAC, risk, approval, verification, rollback,
  and kill switches stay authoritative. Flag tests MUST cover defaults, Settings authorization,
  persistence / audit, unavailable degradation, and shadow / enforce independence.
- **Full-authority development profile:** in an exact test tenant, subscription, and optional
  resource-group scope, one Owner MAY enable, promote, demote, execute, and roll back any registered ActionType; default and production authority remain unchanged. A single-operator production profile MAY let one named operator approve with an effective quorum of one inside normal risk classes.
- Use distinct local variable names for unrelated types in separate branches. Strict mypy fixes
  the inferred type from the first assignment, so reusing one name for different page, result, or
  record types creates avoidable type-check failures.
- Customer-specific behavior MUST be supplied by **dependency injection** - a fork registers its
  implementations at the composition root and selects bindings via config; it MUST NOT edit
  `core/`. See the injectable seams in
  [project-structure.md](../../docs/roadmap/architecture/project-structure.md#customization-via-dependency-injection).
- Use the shared tier vocabulary in code and identifiers: `T0`, `T1`, `T2`, `trust-router`,
  `deterministic-engine`, `rule-catalog`, `risk-gate`, `remediation-pr`, `shadow-mode`, `hil`.

## Docstrings and API Documentation

- New or changed public contracts **SHOULD** document behavior not evident from names and types,
  especially preconditions, side effects, failure behavior, and safety invariants.
- Document arguments, return values, raised errors, and async or ordering guarantees when their
  meaning is not evident from names and types. Do not restate the signature, narrate the
  implementation line by line, or claim guarantees that code and focused tests do not prove.
- Private helpers **SHOULD** have a docstring when they encode non-obvious domain logic, security
  boundaries, state transitions, retry or idempotency behavior, or assumptions needed for safe
  maintenance. Straightforward private helpers do not need one.
- When an existing docstring describes changed behavior or a changed contract, update it in the same
  change. A stale, misleading, or copied docstring is a defect; remove obsolete claims rather than
  preserving them.
- Trivial accessors, unchanged contract-preserving overrides, self-describing test functions and
  fixtures, generated code, and vendored code are exempt unless they carry behavior that a reader
  could not safely infer from the signature and surrounding context.

## Error Handling and Boundaries

- Validate untrusted input at system boundaries only (event ingress, API, config, rule-catalog
  load); do not add defensive checks for states the type system already makes impossible.
- Fail closed: on ambiguity, verification failure, or an unexpected error in an action path,
  abstain or escalate to `hil` rather than executing. Never fail open into an autonomous change.
- Do not swallow errors. Propagate with context, or handle explicitly; empty catch blocks and
  bare excepts are prohibited. Errors that abort an action MUST produce an audit-log entry.
- Error messages and exceptions MUST be English, actionable, and free of secrets or
  customer-identifying values.

## Safety

- Never hardcode secrets, connection strings, subscription IDs, tenant IDs, resource names,
  endpoints, or customer names. Load them from environment or a secret store at runtime.
  Secret scanning (e.g. gitleaks) runs in CI and a positive finding blocks the merge.
- **Deployment resource names** follow the CAF naming convention documented in
  [../../docs/roadmap/deployment/deploy-and-onboard.md § Resource Naming Convention](../../docs/roadmap/deployment/deploy-and-onboard.md#resource-naming-convention).
  The name is decided in Terraform (`infra/`) at plan time; Python code reads it from an env
  var. Never compute a resource name in Python and never bake env/region into a Python
  literal.
- **Resource-type swaps** stay portable via the infra-module boundary in
  [../../docs/roadmap/architecture/csp-neutrality.md § Approved Alternative Azure Implementations](../../docs/roadmap/architecture/csp-neutrality.md#approved-alternative-azure-implementations).
  A swap picks a different sub-module under `infra/modules/<seam>/`; the module's output
  contract stays fixed so callers do not branch on the alternate.
- **Provider Protocols are async by default.** The five I/O-bound seams (`EventBus`,
  `StateStore`, `SecretProvider`, `WorkloadIdentity`, `Inventory`) MUST be declared `async` -
  real backends (Kafka, asyncpg, Key Vault, OIDC exchange, Azure Resource Graph queries)
  block the event loop otherwise. The three CPU / startup-only seams (`SchemaRegistry`,
  `ContractValidator`, `ConfigProvider`) stay sync. Tests rely on `pytest-asyncio` with
  `asyncio_mode = "auto"` (see
  [../../pyproject.toml](https://github.com/dotnetpower/fdai/blob/92f450e5a9aa276093335c798f5a5079013e84ec/pyproject.toml)); no per-test marker required.
- Secrets MUST NOT be written to logs, audit entries, error messages, test fixtures, or
  committed config. Access secrets through an injected provider, never a global read at import.
- Keep the repo customer-agnostic; customer-specific values and logic belong in a fork
  (see [generic-scope.instructions.md](generic-scope.instructions.md)).
- Every autonomous state-changing action path MUST implement all seven safeguards: stop-condition, tested rollback, blast-radius limit, successful what-if/dry-run, logical-target lock, idempotency
  with duplicate suppression, and audit intent before effect plus terminal closure. Missing one
  blocks merge; effect verification gates success. Pure read paths use their read contracts instead.
- In the full-authority development profile, recreation or teardown is bounded recovery for disposable test resources; a typed no-preview receipt with exact target revision and Owner confirmation satisfies the dry-run slot when Azure exposes no what-if API. Other safeguards remain unchanged.
- **ActionType schema is the enforcement surface for those invariants.** New ontology
  `ActionType` declarations MUST supply `rollback_contract` from the enum
  (`pr_revert` / `scripted` / `pitr` / `snapshot_restore` / `state_forward_only`) - the
  legacy `none` value is gone. A genuinely one-way mutation sets `irreversible: true` and
  is routed HIL+quorum by the risk-gate; it never uses `rollback_contract` to silence the
  invariant. The full-authority development and single-operator production profiles record the original quorum but MAY use their one approver as the effective quorum without inventing identities. Preconditions and stop_conditions belong on the ActionType, not the executor.
- Autonomous actions MUST be idempotent: re-delivery of the same event or a retried action
  MUST NOT cause duplicate changes. Use a stable idempotency key and deduplicate on it.
- Default new actions to **shadow mode** (judge and log only) - every upstream ActionType
  declares `default_mode: shadow` and a measurable `promotion_gate`. Promotion to enforce
  is an explicit, separately reviewed change, never bundled with the capability's first PR,
  and MUST measure the promotion_gate on the frozen scenario set before merging. The full-authority development profile MAY promote or roll back immediately in its test scope, but its receipt cannot satisfy production promotion. An installation operator's attributed override promotion changes only that installation's registry and never satisfies upstream promotion evidence.
- The audit log is append-only and MUST record, per action: event id, tier, decision,
  idempotency key, actor identity, timestamp, shadow-vs-enforce mode, and rollback reference.

## Logging and Observability

- Emit structured logs (key-value / JSON), not free-form strings. Every log line for an action
  MUST carry a correlation/event id so a decision can be traced end to end.
- Use consistent levels: `error` (action failed or safety abort), `warn` (degraded/escalated),
  `info` (lifecycle and decisions), `debug` (diagnostic). Do not log secrets or customer values.
- Instrument the control loop with metrics for the KPIs that matter: per-tier volume, LLM
  escalation rate, auto-vs-`hil` ratio, action success/rollback counts, and shadow-mode outcomes.

## Determinism and LLM Use

- Prefer a deterministic rule for any repeatable decision. Reach for an LLM only after the
  T0/T1 tiers cannot resolve the case; target keeping LLM inference at ~5-10% of events.
- LLM (T2) output MUST pass the quality gate before it can execute: mixed-model cross-check,
  a verifier that re-validates the proposed action against policy-as-code and what-if, and
  grounding with rule/policy citations. Execution eligibility is granted by deterministic
  verification, never by the model alone; abstain when unsupported.
- LLM prompts, model IDs, and thresholds are configuration, not hardcoded literals, so they can
  be versioned and swapped without code changes.

## Dependencies and Versioning

- Pin dependencies with a lockfile; CI installs from the lockfile only. Do not float versions.
- New third-party dependencies require justification in the PR and MUST have a compatible OSS
  license; prefer OSS and CSP-neutral libraries over vendor lock-in.
- Keep dependencies current via reviewed, isolated bump PRs; a scheduled vulnerability scan
  (e.g. dependency audit) runs in CI and high-severity findings block the merge.

## Testing

- **External work ordering:** read-only diagnostics MAY run when needed. Before mutation, deployment,
  remote evaluation, or publication, run focused checks. Source-consuming remote workflows MUST use
  an immutable pushed SHA with required CI and preflight; local commands need no artificial commit.
  Local validation-queue receipts are optional and MUST NOT block another session.
- **Edit loop**: run the smallest executable test that can falsify the current change. Do not run a
  package, subsystem, or repository suite when one test file or node id is sufficient.
- **Parallel sessions**: make and test every change in its own linked worktree, as defined in
  [Parallel Sessions and Git](../copilot-instructions.md#parallel-sessions-and-git-must); never run
  bare `make test-changed` over another session's dirty or untracked paths.
- **Single Responsibility & file-size ceiling (SRP)**: keep source files modular and below
  **2,000 lines**. When a module grows beyond 2,000 lines or accumulates unrelated responsibilities,
  split it into cohesive submodules (`<module>/mod.rs` + responsibility-scoped files, or bundled
  frontend submodules) while preserving public APIs and route contracts.
- **Completed batch**: run the owning focused tests once. Use `make test-changed` when the tests
  do not already cover the complete change, only over task-owned isolated inputs. For committed
  work, `make test-changed DIFF=<base>..<commit>` selects missing coverage; it is not a mandatory
  second pass after the same content passed locally. Never commit merely to obtain a test identity.
- **Result reuse**: a local pass is reusable only when the selected inputs, owning tests, checker
  code, configuration, locked dependencies, tool versions, and relevant environment are unchanged.
  Commit metadata alone does not invalidate it. Git-history checks also bind their comparison
  history. Unknown dependencies or mutable external state require fresh checks. Verify delivered
  bytes against the tested inputs; never associate a dirty checkout's result with a clean commit.
  Cache misses, corruption, or unavailable evidence trigger the owning check, not a successful
  fallback. Local cache entries cannot satisfy CI, image provenance, or deployment authorization.
- **Focused pytest facade**: use direct `uv run pytest -q --no-cov <path>` or
  `bash scripts/verify.sh --full <path>` for pytest only. Run additional owning static checks
  separately when needed. A path is mandatory; pathless `--full` is rejected.
- **Whole-repository suite**: `bash scripts/verify.sh --all` and `make validation-all` require an
  explicit local whole-suite request. A merge/release request alone does not require duplicating
  authoritative CI locally. If the changed-test selector cannot bound impact, report that fallback
  before escalating. Never run a whole suite after each edit, batch, commit, or push.
- **Delivery boundaries**: distinguish locally verified implementation from pushed-SHA CI and
  deployment completion. Push only when requested, then record the exact run once; do not poll,
  dispatch, or retry to test an iteration. Keep required merge and deployment evidence checks.
  An explicitly authorized `pr-delivery` operation MAY start the canonical one-time
  `fdai-xtask pr-delivery-watch` after publication. It observes one pinned PR and may request
  protected merge only when all observed checks pass or skip and GitHub reports a clean merge
  state. The watcher MUST stop on a verified merge, failed check, conflict, identity mismatch,
  total deadline, or no-progress deadline. It MUST NOT push, diagnose or repair CI, resolve
  conflicts, alter protection, carry credentials in arguments, or become a general remote-work
  polling loop.
  Build, scan, publish, and attest release images for explicitly selected candidates; retain
  targeted packaging checks for build and runtime dependency changes. Promote the same verified
  digest, rechecking evidence freshness and policy rather than rebuilding at each environment.
- Diff-scoped testing is a development feedback optimization, not proof of complete regression or
  coverage. It MUST NOT replace relevant safety property tests, focused slice verification, or the
  authoritative full coverage/regression gates at merge and release boundaries.
- Cover the `deterministic-engine` and `risk-gate` with unit tests; these are the safety core
  and MUST hold a high coverage bar (target ≥ 90% line/branch, enforced as a CI gate).
- Use fixtures for rule-catalog entries and event payloads; keep them English and secret-free.
  Fixtures follow the normalized rule schema (`id, source, severity, category, resource-type,
  check-logic, remediation`) so they exercise real shapes.
- Add a regression test with every rule change and every fixed defect; the continuous update
  pipeline (source watcher → shadow evaluation → regression → promote/rollback) depends on them.
- Use property-based tests for the risk gate and idempotency: high-impact execution has human approval, silence grants nothing, irreversible standing authorization and shadow mutation occur only in the full-authority development profile, and re-applying an action is a no-op.
- Every autonomous action path MUST have a shadow-mode test proving it judges and logs without
  mutating, plus a rollback test proving the rollback path restores prior state.
- Do not weaken, mock away, or skip safety checks to make tests pass. Tests MUST be
  deterministic (seed randomness, no reliance on wall-clock or live network).

## Commits and PRs

- Small, focused commits with clear English messages describing intent. Use Conventional
  Commits (`type(scope): summary`, e.g. `feat(risk-gate): ...`, `fix(rule-catalog): ...`).
- Actions taken by the control plane are delivered as remediation PRs, not out-of-band edits.
- A PR MUST state intent and relevant verification. Require safety-mode evidence only for autonomous
  action changes. PRs MUST NOT introduce customer-identifying values.

## Formatting

- Code and Markdown MUST pass the repo formatter and linter in CI before review; formatting is
  not a review discussion. Wrap prose and comments at a consistent width and end files with a
  single trailing newline.
