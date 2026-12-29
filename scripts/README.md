# Repository Scripts

The `scripts/` tree contains repository automation grouped by the subsystem it
operates. Keep `verify.sh` at the root as the stable local and CI verification
entry point; place other scripts in the domain directories below.

## Layout

| Path | Responsibility |
|------|----------------|
| `verify.sh` | Runs every Rust gate and the whole workspace test suite. It takes no options. |
| `quality/architecture/` | Recorded baselines of the removed Python checks. No script reads them. |
| `quality/localization/` | The message-catalog check. |
| `quality/repository/` | Markdown-link and Terraform security checks. |
| `integrity/` | Framework-surface protection, manifest generation, signing, and offline verification. |
| `catalog/` | Source tables of the framework guidance. |
| `deployment/local/` | Local pgvector and Redpanda development stack lifecycle. |
| `deployment/azure/` | Azure provisioning, deployment-plan, runner, and environment operations. |
| `deployment/service/` | State migration, peer state capture, and health checks of one deployed service. |
| `deployment/scenario-lab/` | Preparation and cleanup of the scenario lab. |
| `security/` | Code-security analyzer build and security benchmarks. |
| `build/` | Builds selected service modules. |
| `agent/` | Hooks that coding agents run before and after a tool call, the lock of the shared local services, and the private content check. |
| `operations/` | Operator tools that run FDAI capabilities locally, such as the containerized code-security folder scan. |
| `automation/` | Git auto-pull, branch freshness, and the temporary test database. |
| `lib/` | Stable machine-readable support data shared by repository scripts. |

## Conventions

- Run scripts from the repository root unless their usage text says otherwise.
- Resolve the repository root without relying on the script's directory depth.
- Put a new script in the directory that owns its behavior. Do not add another
  root-level entry point unless it is a stable facade used across domains.
- Keep tracked root entry points in `scripts/lib/root-file-allowlist.txt`. No check reads this
  list today, so update it by hand; internal plans, reviews,
  and campaign records belong under `docs/internals/` or their owning subsystem.
- Update CI workflows, Git hooks, tests, and documentation in the same change
  whenever a script path moves.
- Keep shell scripts executable and cover behavior-bearing scripts with focused tests in a `tests/`
  folder next to them.
- The background Git auto-pull checks local dirty and rebase
  state before contacting the remote. It fetches only when the checkout can safely fast-forward.
- The one-time PR delivery daemon is started only by the `pr-delivery` skill after explicit
  publication authorization. It owns one PR in a clean linked worktree, keeps every branch update
  local-first, and terminates on a completed merge or any bounded failure condition.

## Run changed tests

List the crates that a committed range reaches, and then test the ones that you need:

```bash
cargo run -p fdai-xtask -- affected-crates --base origin/main --head HEAD
cargo test -p <crate>
```

The first command prints one crate per line, `ALL` when the change can reach the whole workspace, or
`NONE`. It reads commits only, so it does not see uncommitted changes.

Some tests need PostgreSQL and are marked `ignored`. This helper starts an empty server in Docker,
passes its address to the command in `FDAI_VALIDATION_DATABASE_URL`, and removes it afterwards:

```bash
scripts/automation/with-local-test-database.sh \
  cargo test -p fdai-isolated-executor --lib -- --ignored
```

## Verification

The Git hooks run the checks at the right time. Install them once with `make hooks-install`:

- `pre-commit` runs `fdai-xtask pre-commit` and blocks commits in the primary checkout.
- `pre-push` runs `fdai-xtask pre-push`, the integrity checks, and the tests of the affected crates
  against the committed content.

`make check` runs every gate and all tests. `bash scripts/verify.sh` does the same without the Make
targets. Use them only when you want the whole suite; follow the
[Testing contract](../.github/instructions/coding-conventions.instructions.md#testing) for what to run
and when to reuse a result.

The validation queue, the session handover, the worktree cleanup, the edit reservations, the roadmap
verification, and the implementation campaign were removed in the Rust cutover on 2026-12-08.
