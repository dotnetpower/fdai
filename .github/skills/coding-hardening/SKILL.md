---
name: coding-hardening
description: |
  FDAI coding-hardening loop: pick a safety-core or low-coverage module,
  find real defects honestly, harden one focused change, verify with the
  focused gate stack, and commit one explicit hardening batch. Complements
  `.github/prompts/critique-batch.prompt.md` and
  `.github/prompts/harden-coverage.prompt.md` (the runnable slash-commands
  built on top of this skill). Load when doing "critique-and-harden" or
  "coverage hardening" work, when triaging a suspected bug, or when
  extending tests around the >= 90% safety-core coverage floor.
version: 1.2.0
scope: repository
---

# Coding Hardening Loop

The FDAI codebase runs a repeatable "critique -> harden -> verify -> commit"
loop on its safety-core modules. This skill is the long-form version of
that loop; the two prompt files above are the one-shot invocations. Use
this skill when a maintainer says "code hardening", "critique this
module", or asks you to add tests to raise coverage.

## When to Use This Skill

Use when you are asked to:

- Find and fix real bugs in a specific FDAI module (a critique batch).
- Add tests that lift a low-coverage module toward the 90% floor.
- Review a safety-core module (judgment, approval, execution, rollback,
  event log, audit) for invariant violations.

Do NOT use for:

- Feature work with a design change (that is a docs-first PR).
- Any change under `services_rs/core-control-plane/src/**` without also loading the
  Agent Pantheon safe-edit prompt.

## Priority Modules (safety core)

Pick one that has NOT been hardened in this session. See
[docs/roadmap/architecture/code-map.md](../../../docs/roadmap/architecture/code-map.md)
for the full 45-subsystem index.

- `crates/core/fdai-agents/src/judge.rs` (what a signal may lead to)
- `crates/core/fdai-agents/src/change.rs`, `readiness.rs`, and `promotion.rs`
- `services_rs/isolated-executor/src/` (execution, undo, and target locks)
- `services_rs/core-control-plane/src/agent_runtime/store.rs` (event log and redelivery)
- `services_rs/core-control-plane/src/agent_runtime/agents/forseti.rs` (Judge)
- `services_rs/core-control-plane/src/agent_runtime/agents/people.rs` (Var, Approver)
- `services_rs/core-control-plane/src/agent_runtime/agents/thor.rs` (Responder)
- `services_rs/core-control-plane/src/agent_runtime/agents/saga.rs` (audit chain)

## The Loop

**When the user explicitly requests a critique/coverage hardening batch or invokes its prompt,
one batch = one focused change = one commit.** Merely discovering this skill while fixing a bug
does not authorize a commit.

### 1. Critique honestly

- Read the module and its adjacent modules (imports, callers).
- For an observed error, read the construction site before interpreting the rendered message. Trace
  the value from its producer through the consumer and authority boundary; fix the producer or
  violated invariant rather than masking the failure downstream. Add consumer-side diagnostic
  context only when the producer cannot yet be identified, and redact bounded values first.
- List real defects: safety-invariant violations (stop-condition /
  rollback / blast-radius / audit), off-by-one, ordering hazards,
  fail-open branches, missing idempotency, non-async where async is
  required (see the async-seam table below).
- **Do not fabricate.** If no real defect is found, say so and either
  pick a different module or switch to coverage-driven hardening
  (test-only, 0 production risk).
- Recording a "false-positive after verification" is a legitimate
  outcome. Example from repo memory: `lock.py::snapshot()` looked
  like a "dict changed size" hazard, but the asyncio single-thread
  execution model made it impossible. The finding was rejected as an
  "impossible-state defense" and no code was added.

### 2. Harden

- Fix ONE finding per batch. Do not blend fixes.
- **Fail closed**: ambiguity / verification failure / unexpected error
  MUST abstain or route HIL. Never fail open into an autonomous
  change.
- No empty catch, no bare `except`. Errors carry context and are
  logged with a correlation id.
- No defensive code for impossible states. Validate at system
  boundaries (event ingress / API / config / rule-catalog load) only.

### 3. Verify

- Follow [Testing](../../instructions/coding-conventions.instructions.md#testing) for validation
  scope, input-based result reuse, and delivery authority.
- Run `cargo test -p <crate> <test-name>` for the completed logical batch. Unrelated edits or commit
  metadata do not invalidate a pass.
- Use `cargo run -p fdai-xtask -- affected-crates --base <base> --head <commit>` only to fill gaps in
  known test ownership, with isolated task-owned inputs. A committed range may select missing tests,
  not mandate a second pass.
- Whole-repository validation requires an explicit local whole-suite request, not merely a
  campaign end, merge, or release. Required pushed-SHA CI remains authoritative.
- For coverage-driven work, use the coverage recipe below.
- Safety-core property tests MUST still pass unchanged:
  - "high-risk never auto-executes"
  - "shadow mode never mutates"
  - "re-applying an action is a no-op"

### 4. Docs-first / docs-after

- If behavior, a DI seam, a config key, or a schema changed, update
  the affected docs (English + `-ko.md`) in the same commit. Docs and
  code never drift.
- New injectable seams are added to
  [project-structure.md § Customization via Dependency Injection](../../../docs/roadmap/architecture/project-structure.md#customization-via-dependency-injection).

### 5. Commit per file

- `git add <file>` (never `git add -A` while the tree is dirty).
- Conventional Commits, scope = touched subsystem:
  - `harden(<scope>): <what you fixed>` for a safety hardening.
  - `test(<scope>): cover <module>` for coverage-only.
  - `fix(<scope>): <what you fixed>` for a plain bug fix.

### 6. Run external follow-up only after focused validation

- Do not watch, rerun, or troubleshoot GitHub Actions while a hardening batch is still being edited
  or while its focused checks are failing. Keep the critique loop local until the batch commits.
- Remote CI investigation, Azure operation, remote evaluation, and container image work are not
  implied by hardening. Run them only when the current request explicitly includes that external
  follow-up. Finish focused checks and commit the exact revision first. Deployment and release work
  targets a pushed SHA whose required CI checks are green.
- A remote failure belongs to the exact tested commit. If the current request includes a local fix,
  stop remote work, return to step 2, and rerun the focused check after that fix. Do not rerun the
  remote operation unless the user explicitly requests it.
- Build container images from the tested commit in a clean checkout or isolated worktree. Never
  let uncommitted hardening work leak into an image used for deployment.

## Coverage-Driven Recipe

The 0-risk companion to the critique loop: raise coverage without
touching production paths. The Python coverage command was removed on 2026-12-08 and the
repository has no Rust coverage tool, so nothing measures or enforces the 90% floor today.

1. Reuse the campaign candidate list, an available coverage report, or recorded CI coverage hints.
   Older reports may guide selection; reuse as verification evidence only under the Testing
   contract. Do not fetch remote evidence or run a whole-tree baseline just to choose one module.
2. Rank available candidates by coverage, excluding testing fakes. If no report exists, select one
   safety-core module and compare its branches with its owning tests by hand. Record candidates and
   missing branches for later batches; do not claim a global ranking from partial evidence.
3. Pick one module with untested branches. List them.
4. Add tests that exercise exactly those branches. Deterministic:
   seed randomness, no network, no wall clock.
5. Run `cargo test -p <crate> <module>`.
6. Commit: `test(<scope>): cover <module>`. State a percentage only if a tool measured it.

At campaign completion, report the branches you covered and the remaining candidates.

## Async-Seam Table

Five provider Protocols are `async` (real backends block the event
loop otherwise); three are sync.

| Seam | Async? | Reason |
|------|--------|--------|
| EventBus | async | Kafka / Event Hub over `:9093` |
| StateStore | async | asyncpg / Postgres |
| SecretProvider | async | Key Vault + PE round-trip |
| WorkloadIdentity | async | OIDC token exchange |
| Inventory | async | Azure Resource Graph queries |
| SchemaRegistry | sync | in-process registry |
| ContractValidator | sync | Pydantic model validation |
| ConfigProvider | sync | startup-only load |

Do not flip either category.

## Traps to Avoid

- **`git add -A` with maintainer WIP present**: stages the maintainer's
  in-progress files into your commit. Use per-file `git add`.
- **`replace_string_in_file` with escaped quotes**: writing `\"` inside
  the tool's `newString` parameter puts a literal backslash-quote in
  the file. Use real quotes and let the tool handle escaping. Grep for
  `\\"` after a big edit to catch this.
- **`check && ... && git commit` chain that silently stops**: a
  failure with no output leaves the chain half-done. After a chained
  commit, always run `git log --oneline -1` to confirm the commit
  landed.
- **`mentioned()` in agent introspection**: uses `[a-z0-9-]+`, does
  NOT match underscore or dot. For tests, use single-token bucket /
  scope names (`rg-1`, `vms`, `keep`).

## Related

- Runnable prompts:
  [.github/prompts/critique-batch.prompt.md](../../prompts/critique-batch.prompt.md),
  [.github/prompts/harden-coverage.prompt.md](../../prompts/harden-coverage.prompt.md).
- Rule contract:
  [.github/instructions/coding-conventions.instructions.md](../../instructions/coding-conventions.instructions.md).
- Agent-code rules (auto-loaded for `services_rs/core-control-plane/src/**`):
  [.github/instructions/agent-pantheon.instructions.md](../../instructions/agent-pantheon.instructions.md).
