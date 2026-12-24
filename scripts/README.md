# Repository Scripts

The `scripts/` tree contains repository automation grouped by the subsystem it
operates. Keep `verify.sh` at the root as the stable local and CI verification
entry point; place other scripts in the domain directories below.

## Layout

| Path | Responsibility |
|------|----------------|
| `verify.sh` | Stable facade for the fast and full repository gate suites. |
| `quality/architecture/` | Source-boundary, file-size, and subsystem fan-out gates. |
| `quality/localization/` | Translation, readable Korean, message-catalog, and derived-document checks and fixers. |
| `quality/repository/` | Repository-wide punctuation, GUID, and Markdown-link hygiene. |
| `integrity/` | Framework-surface protection, manifest generation, signing, and offline verification. |
| `governance/` | Architecture review, agent stewardship, governance transitions, and exemption expiry. |
| `catalog/` | Rule and chaos-scenario ingestion, generation, validation, execution, and evidence tools. |
| `deployment/local/` | Local pgvector and Redpanda development stack lifecycle. |
| `deployment/azure/` | Azure provisioning, deployment-plan, runner, and environment operations. |
| `deployment/release/` | Runtime-release assembly, deployment bundle and offline kit staging, signing, license issuing, complete or toolchain-only air-gap drills, and productization verification. |
| `operations/` | Operator tools that run FDAI capabilities locally, such as the containerized code-security folder scan. |
| `automation/` | Session, workflow, Git auto-pull, bounded PR delivery, and diff-scoped test helpers. |
| `lib/` | Stable machine-readable support data shared by repository scripts. |

## Conventions

- Run scripts from the repository root unless their usage text says otherwise.
- Resolve the repository root without relying on the script's directory depth.
- Put a new script in the directory that owns its behavior. Do not add another
  root-level entry point unless it is a stable facade used across domains.
- Keep tracked root entry points in `scripts/lib/root-file-allowlist.txt`. The root-layout check
  runs on every commit and also rejects non-ignored untracked root files; internal plans, reviews,
  and campaign records belong under `docs/internals/` or their owning subsystem.
- Update CI workflows, Git hooks, tests, and documentation in the same change
  whenever a script path moves.
- Keep shell scripts executable and cover behavior-bearing Python scripts with
  focused tests under `tests/integration/scripts/`.
- The background Git auto-pull checks local dirty, rebase, and centralized-validation
  state before contacting the remote. It fetches only when the checkout can safely fast-forward.
- The one-time PR delivery daemon is started only by the `pr-delivery` skill after explicit
  publication authorization. It owns one PR in a clean linked worktree, keeps every branch update
  local-first, and terminates on a completed merge or any bounded failure condition.

## Run changed tests

Use the diff-scoped runner during the edit loop. It includes tracked, staged,
and untracked working-tree changes, then maps source and repository data to the
pytest paths that own them. Behavior-bearing script support data, including
design routes, framework surface lists, baselines, and allowlists, maps to the
script test suite. Renames are evaluated as a deletion plus an addition so both
the old and new owning test areas run. For Python sources, a static import graph
adds direct and transitive consumer tests outside the mirrored test directory:

```bash
make test-changed
```

To test all changes on a branch, pass a Git diff range:

```bash
make test-changed DIFF=origin/main...HEAD
```

Each pytest shard starts through the locked `uv` development environment, so it always satisfies
the repository's Python version and dependency contract instead of inheriting a system pytest.
The static import graph is cached under `.pytest_cache` and reparses only changed Python files.
Adding, deleting, or moving a source module invalidates the complete graph so module resolution
cannot reuse a stale inventory.

Changes to global Python test configuration, repository configuration data,
database migrations, composition wiring, policy data, rule catalog data or
loaders, shared contracts and provider interfaces with cross-repository
consumers, Python files outside a known source layout, and mapped test paths
that don't exist select the full suite. The focused runner doesn't collect
coverage and doesn't replace `make test` or `bash scripts/verify.sh --all` at
a merge or release boundary.
Non-Python fixtures under `services_rs/core-control-plane/tests/` and package resources under `src/` also
select the full suite because their consumers can't be inferred from imports.

Known repository inputs can declare a narrower owner before that fail-safe. For
example, `config/service-decomposition.json` maps to `services_rs/core-control-plane/tests/scripts`.
The static import graph retains exact impacted test files instead of replacing a broad result with
whole service-owned suites, so unrelated tests do not re-enter the focused development loop.

The runner executes non-integration tests first in a sanitized environment. It
executes selected `integration` tests only when
`FDAI_CHANGED_TEST_INTEGRATION=1` and `FDAI_DATABASE_URL` points to a dedicated
validation database; a configured local runtime database alone never opts in.
The local full-stack preparation starts an isolated PostgreSQL cluster on loopback
port `5433`, writes its ignored DSN as `FDAI_VALIDATION_DATABASE_URL`, and the
central validation queue maps only that value into integration-test processes. An
integration-only change without opt-in still exits successfully after confirming
that integration tests were selected.
For a direct local test run, `python3 scripts/automation/with-local-test-database.py <command>`
binds `FDAI_DATABASE_URL` to that same loopback validation cluster without printing the DSN, and
refuses a non-loopback host or the runtime port `5432`.
The exact repository inputs that CI classifies as Python-impacting are covered
by a regression test so local and CI selection can't drift silently.
Selections with at least 20 pytest paths use up to eight xdist workers by
default; smaller selections stay single-process to avoid worker startup cost.
Override the cutoff with `FDAI_CHANGED_TEST_PARALLEL_THRESHOLD` and the worker
cap with `FDAI_PYTEST_MAX_WORKERS`.

## Verification

Parallel worker sessions run focused tests only. Commits are not automatically added to the
shared validation queue, and normal pushes do not require local queue receipts. CI is the
authoritative integration validator for each pushed SHA.

The pre-tool guard also reserves each edited repository path for the current agent session. A
second session is blocked only while that reservation is at most 30 minutes old and the target is
still dirty. The same session refreshes its reservation on each edit, and a clean target can be
claimed immediately. Reservations live under the Git directory and never enter a commit.

When the user explicitly directs a session to supersede an active reservation, copy the owner
session from the collision message into the next `apply_patch` explanation as
`FDAI_EDIT_OVERRIDE=<owner-session>`. The marker applies to that one patch only, must match the
current reservation owner exactly, and transfers only the paths named by the patch. The reservation
records the superseded session and override time. Design-context, protected-path, commit-scope,
destructive-Git, and validation-route checks still run normally; the marker bypasses none of them.

For an explicit manual queue diagnostic, enqueue the exact revision and use the optional
`Integration Validator` custom agent:

```bash
python3 scripts/automation/validation_queue.py enqueue HEAD
make validation-status
make validation-run
```

The runner takes a non-blocking repository-wide lock and resets one persistent,
isolated detached worktree to the current integration `HEAD`. It reuses local
Python caches and the installed Console and CLI dependency trees from any
available linked worktree. Dependency synchronization is skipped when the
locked dependency files and selected Python interpreter have the same digest.

An explicit `wake` request updates one latest-HEAD request and reuses one stable background drain
worker. Failed runs stop for repair instead of retrying continuously. Background validation is
limited to 180% CPU and at most two deterministic changed-test shards. A manual Integration
Validator run keeps the adaptive one-to-four-shard range based on CPU load and available memory.
Set `FDAI_PYTEST_MAX_WORKERS` to lower that foreground cap. Each shard records status, duration,
and a pass marker under the shared queue state. The marker binds the shard command, the
working-tree bytes, and the project interpreter environment, so a retry with unchanged inputs skips
completed shards while rerunning failed ones, and any source, test, lock, or installed-package
change reruns every shard.

Each stage records its duration and cache status in the run record and commit
receipts under `.git/fdai-validation-queue/`. If a late gate fails, a retry at
the same base, `HEAD`, mode, integration settings, database identity, and local
resolved-model digest reuses successful changed tests and individual gates.
Changing any of those inputs invalidates the matching cache. A failed gate
leaves the commits pending. A successful optional run writes per-commit diagnostic receipts. The
pre-push hook does not read or require them.

The optional queue also runs the complete pre-push structural gate set and binds its input digest
to each receipt. Normal pre-push validation always runs the structural gates against an isolated
exact committed snapshot, independent of optional queue state.
The hook uses the remote ref that Git already negotiated for the push to check
fast-forward ancestry and the outgoing range. It doesn't issue a duplicate
network fetch before validation.

When changed tests fail and a descendant fix commit is queued, the runner keeps
the failed pytest node IDs outside the detached worktree. The next run combines
those failures with tests selected from the failed-`HEAD`-to-fix-`HEAD` delta
instead of repeating every test that already passed. Reuse requires the same
validation base, mode, dependency fingerprint, integration setting, database
identity, and local resolved-model digest. Changes to the selector, queue
runner, impact resolvers, or any `conftest.py` restart the complete changed-test
stage. Integration-enabled runs also restart the complete stage because their
two pytest phases don't yet provide a complete partial-run proof. Receipts
record the source `HEAD` and number of resumed failures.

Inspect whether one exact revision has an optional diagnostic receipt:

```bash
python3 scripts/automation/validation_queue.py check-commit HEAD
```

This command is diagnostic only. It does not authorize push, CI, deployment, or release work.
External work follows focused checks and a focused commit; deployment and release target a pushed
SHA whose required CI and protected workflow preflight pass.

Preview completed worktrees that are eligible for conservative cleanup:

```bash
make worktree-maintenance
make worktree-cleanup MIN_AGE_HOURS=24
```

The default command is read-only. Apply mode removes only registered worktrees
that are clean, already reachable from `main`, older than the minimum activity
age, outside the primary and validator paths, and unused as a current directory
by any visible process. Dirty, unmerged, recent, and active worktrees stay in
place. Pending queue records for a removed path move to `retired/` only when the
same commit already has a validation receipt.

Every successful local commit writes a concise handover record under the Git
common directory at `.git/fdai-handovers/`. The record contains the commit,
subject, branch, source worktree, and changed repository paths. It doesn't copy
file contents, logs, prompts, credentials, or environment values. Start a new
session with:

```bash
bash scripts/automation/resume.sh
```

The report selects the newest recorded commit relevant to the current history
and resolves its validation state from the central receipt directory at read
time.

`make validation-status` lists only pending commits reachable from the current
`HEAD` and summarizes pending work on other branches or worktrees. Show every
pending id only when diagnosing queue history:

```bash
python3 scripts/automation/validation_queue.py status --all
```

Run the whole repository suite only at an explicit merge or release boundary:

```bash
make validation-all
```

Worker sessions may still use `bash scripts/verify.sh --full <path>` for one
focused pytest target. Direct fast/all verification and unscoped test-tool runs
are denied by the workspace `PreToolUse` hook so parallel sessions do not duplicate
repository-wide load. The pre-push hook runs Python structural gates with the
project interpreter selected by `uv`, so those gates parse the same supported
language version as CI.

The same hook records route-selected design documents once per agent session and checks their
content hashes only for high-risk edits. Treat documentation synchronization as a batch boundary:
read the routed context once, iterate on code with focused checks, then update the affected design
documents once after behavior stabilizes and run the final focused validation. Docs-first requires
current design context before implementation; it does not require rewriting a document before each
code edit. The dispatcher can inspect nested parallel payloads, but current VS Code builds do not
invoke workspace hooks for wrapper-contained reads. Route-required documents therefore still use
individual `read_file` calls until the host forwards those payloads. Nested edits and commands are
checked before reads when a host does forward a batch, so a concurrent read cannot satisfy an edit
in the same batch. Docs-after is evaluated against the completed diff, not each intermediate tool
call.

## Roadmap implementation verification

The roadmap verification pipeline treats each canonical English document and its
Korean translation as one durable job. Queue state, leases, receipts, diagnostics,
and the append-only ledger live under the Git common directory at
`.git/fdai-roadmap-verification/`, so linked worktrees and process restarts share one
campaign without committing runtime state.

Synchronize the tracked `docs/roadmap/**/*.md` inventory and inspect progress:

```bash
make roadmap-verification-sync
make roadmap-verification-status
```

`report` mode gives Copilot read-only file discovery, search, and shell tools in
an isolated worktree but no write tool. It records `reviewed`, `gap_found`,
`designed`, `not_applicable`, or `blocked` evidence and removes the temporary
branch. Before returning a result, the worker confirms that every reported evidence
path exists exactly as written relative to the repository root:

```bash
make roadmap-verification-report
```

Retry one failed report job without claiming newer queued work:

```bash
make roadmap-verification-retry
```

`apply` mode is for the dedicated clean campaign worktree created by the timer
installer. It may implement a verified gap, add focused tests, update both document
variants, and commit. The orchestration layer then independently runs the diff-based
test selector and translation gate, checks `code_verification_status` and
`code_verified_at` frontmatter, and fast-forwards the campaign branch only when every
check passes:

```bash
make roadmap-verification-apply
```

Receipts retain the exact evidence paths, their content digest, the document blob,
the tested commit, and the independent checks. A later document, route mapping, code,
or test evidence change invalidates the receipt and returns the job to `queued`.
Ambiguous design stays `blocked`; it never receives an implementation receipt.

Install a persistent user-systemd timer in report mode first:

```bash
python3 scripts/automation/install_roadmap_verification_timer.py install
```

After reviewing report outcomes, reinstall in apply mode to use the cumulative
`roadmap-verification/campaign` worktree:

```bash
python3 scripts/automation/install_roadmap_verification_timer.py install --apply
```

Each timer tick exits after at most one document. Recent Copilot activity and fresh
`.improve/sessions/*.lease` files hold the cycle. If a process stops mid-job, the
lease expires and the next tick reclaims that same document before selecting another.
Create `.git/fdai-roadmap-verification/STOP` or `.improve/STOP` for an explicit pause.
Removing the timer leaves the campaign branch, receipts, and diagnostics intact:

```bash
python3 scripts/automation/install_roadmap_verification_timer.py remove
```

### Randomized implementation campaign

The randomized implementation campaign is a separate, explicit apply-only workflow. It scans
immediate `docs/roadmap/<folder>/` groups for canonical English documents that still contain an
unchecked task. A cycle randomly chooses only among folders with at least two eligible documents,
then gives Copilot the complete candidate list for that folder. On every tick, the runner also
discovers the current repository's registered GitHub Project issues. It selects only open `Ready`
or `In progress` items with an unchecked Exit criteria or Acceptance criteria task and without a
`blocked` or `completed` label. `In progress` work is resumed first, followed by project priority
and issue number. The selected issue body is included in the bounded worker contract, and all 10
documents must directly advance one of its unchecked criteria.

One accepted batch must commit updates for exactly two English/Korean document pairs, focused
implementation and test evidence, at least 20 critique and hardening rounds, and no verified
finding above Low. The orchestration layer independently runs the diff-selected tests and
translation check. It then registers every batch commit with the central validation queue. A new
batch waits until the previous campaign HEAD has a central validation receipt.

The timer allows at most two active interactive FDAI sessions inside a 900-second activity window.
It treats repository session leases and recent Copilot logs from this VS Code workspace as
overlapping observations, so one editor session is not counted twice and activity in another
repository cannot hold FDAI. The default local and WSL workspace-storage ids are derived from this
repository path. Set `FDAI_VSCODE_WORKSPACE_STORAGE` to the exact workspace-storage directory for an
unrecognized VS Code remote. Three or more active FDAI sessions hold the cycle. Each tick runs at
most one batch, and the persistent timer repeats until it is stopped. Starting still requires an
explicit command, but the issue number is resolved from the project at runtime:

```bash
make roadmap-implementation-start
make roadmap-implementation-status
```

When a registered issue is selected, the runner uses the existing project lifecycle command to
move it to `In progress` on a best-effort basis. If no eligible issue exists, the tick exits without
repository changes. If GitHub Project discovery is unavailable, the cycle holds instead of running
against an unregistered task.

The implementation runs on the isolated `roadmap-implementation/campaign` branch in the sibling
`fdai-roadmap-implementation-campaign` worktree. It never pushes or deploys. Review and integrate
validated campaign commits into `main` through the normal maintainer workflow. Before selecting an
issue, a clean campaign branch with no campaign-only commits fast-forwards to the current `main`.
If both branches have advanced, the cycle holds instead of implementing from a stale or diverged
base. The timer starts from the primary project checkout and recreates the configured campaign
worktree when its directory and stale Git registration were removed, so a missing isolated
checkout does not leave an enabled timer permanently failing before the runner starts.

Stop repeating without deleting the worktree, branch, ledger, or central receipts:

```bash
make roadmap-implementation-stop
```

Create `.git/fdai-roadmap-implementation/STOP` or the global `.improve/STOP` file for an additional
hold. Remove the user-systemd unit files while preserving campaign state with:

```bash
make roadmap-implementation-remove
```
