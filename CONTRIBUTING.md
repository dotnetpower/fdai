# Contributing to FDAI

Thanks for picking up an FDAI issue. This file is the short procedural
guide. The **substantive contract** for what a PR MUST honor lives in
[.github/instructions/coding-conventions.instructions.md](.github/instructions/coding-conventions.instructions.md)
and the sibling files under `.github/instructions/`; read those first
if you have not already.

For the local environment checklist - Azure `az login`, the optional
private-network VPN, environment variables, and starting the local stack - see
[DEVELOPING.md](DEVELOPING.md).

## Prerequisites

- **Rust stable toolchain** (`rustup` / `cargo`) for the Pure-Rust workspace (`Cargo.toml`).
- A POSIX shell (`bash`), `git`, `curl`, and `make`.
- `docker compose` v2 is optional and only needed for the local Docker data stack (`make dev-up`)
  described in the [Local Development Quickstart](docs/user-guide/local-development-quickstart.md).
- Node.js 22+ is optional and only needed when modifying SPA UI sources under `console/`,
  `lifecycle_rs/release-hub/ui/`, or `lifecycle_rs/hub/ui/`.

## One-time setup

```bash
make hooks-install               # enable the shared tracked git hooks (core.hooksPath=.githooks)
```

`make hooks-install` points `core.hooksPath` at the tracked
[`.githooks/`](.githooks/) directory. The tracked `pre-commit` hook runs
`cargo run --offline -p fdai-xtask -- pre-commit` to enforce Zero-Python, Hexagonal Core, SQL
migration, and hygiene gates before each commit.

`main` changes only through pull requests. Give each change its own worktree and branch, and keep the
primary checkout on `main` for pulling and running local services:

```bash
git fetch origin
git worktree add --no-track -b <type>/<topic> .claude/worktrees/<topic> origin/main
```

The `pre-commit` hook blocks commits in the primary checkout. If your clone is the only checkout and
you prefer to work on a branch inside it, run `git config fdai.allowPrimaryCommit true`. The full
rules are in [Parallel Sessions and Git](.github/copilot-instructions.md#parallel-sessions-and-git-must).

The tracked `pre-push` hook checks the negotiated remote base, merge-conflict markers,
framework-surface integrity, and Pure-Rust workspace gates against
the committed content. Do not bypass hooks; correct the owning failure instead.

Opening the repo in VS Code also runs two folderOpen tasks (see
[`.vscode/tasks.json`](.vscode/tasks.json)): `hooks: install` wires both
tracked hooks automatically, and `git: auto-pull` fetches every 3
minutes and fast-forwards the current branch **only when no tracked file has
uncommitted changes** - keeping everyone close to the remote. Run `git: pull now`
(fast-forward only) from the task list any time you want to sync
manually. Allow automatic tasks when VS Code prompts.

That task stops when VS Code closes. On Linux or WSL with systemd, run `make auto-pull-install` once
to keep the primary checkout current with a user timer instead. The task then exits by itself. Read
the timer's log with `journalctl --user -u fdai-git-auto-pull`, and remove it with
`make auto-pull-uninstall`.

Linked worktrees are never updated automatically, because that would change code in the middle of a
task. When one is behind `origin/main`, the start of a Claude Code session and the `pre-push` hook
report how far, and which files both sides changed.

## Everyday workflow

The [`Makefile`](Makefile) provides local run and validation entry points (defaulting to
`CARGO_FLAGS ?= --locked` so fresh clones fetch exact `Cargo.lock` dependencies automatically):

| Command | What it runs |
|--------|--------------|
| `make console-v1-up` | Runs Pure-Rust FDAI Console v1 on `http://127.0.0.1:5290`. |
| `make release-hub-up` | Runs Pure-Rust FDAI Release Hub + UI on `http://127.0.0.1:8022`. |
| `make lifecycle-hub-up` | Runs Pure-Rust FDAI Lifecycle Hub + UI on `http://127.0.0.1:8021`. |
| `make rust-fullstack-up` | Builds and starts all 9 Pure-Rust Axum services (Core + Operator + Hubs + Console v1). |
| `make rust-fullstack-down` | Stops the local Pure-Rust full-stack services. |
| `make dev-up` / `make dev-down` | Starts or stops optional Docker PostgreSQL (`5432`/`5433`), Redpanda (`19092`), and ClamAV (`3310`). |
| `make lint` | `cargo check --workspace --locked`. |
| `make format` | `cargo fmt --all`. |
| `make gates` | `fdai-xtask` Zero-Python, Hexagonal Core, SQL migration, and hygiene gates. |
| `make test` | `cargo test --workspace --locked`. |
| `make check` | `lint` + `gates` + `test` (broad local Pure-Rust verification). |

The full CI pipeline lives in
[.github/workflows/ci.yml](.github/workflows/ci.yml). During ordinary development, run the
narrowest focused check for the changed behavior. CI is the authoritative integration check for
each pushed SHA; use `make check` only when broad local validation is explicitly requested.
Do not repeat successful checks merely because a commit was created. Match their actual inputs
to delivered content as described in the
[validation stages and reuse contract](.github/instructions/coding-conventions.instructions.md#testing).

### Prepare a release version

> **Status:** `automatic-version.yml` was removed on 2026-12-08, so the steps below can't be run
> today. [release-hub-publish.yml](.github/workflows/release-hub-publish.yml) publishes console
> releases, and [cli-release.yml](.github/workflows/cli-release.yml) builds CLI releases from
> `cli-v*` tags.

Run [automatic-version.yml](https://github.com/dotnetpower/fdai/blob/2799a7cb7dbc4146ba5ed5d7ebc3d1eb2290adeb/.github/workflows/automatic-version.yml) manually
from the `main` branch when you intend to prepare a release. Supply the exact
protected `origin/main` commit as `commit_sha`. With no existing semantic-version
tag, the workflow starts at `v0.1.1`; later runs increment the highest `vX.Y.Z`
tag by one patch (`v0.1.2`, `v0.1.3`, and so on). It updates the Python, console,
and CLI package metadata in lockstep, creates a `chore(release): vX.Y.Z` commit,
and publishes that commit plus an annotated tag atomically. Concurrent runs
recalculate the version and retry instead of reusing a tag.

Ordinary pushes to `main` don't change the package version or create a release
tag. Pull with rebase after preparing a release so the generated package-version
commit is present locally. The workflow requires GitHub Actions to have
`contents: write` permission and the `main` branch rules to allow the
repository's Actions identity to push.

### Quality gates and verification

`make check` runs the full Pure-Rust verification stack defined in [`Cargo.toml`](Cargo.toml),
[`deny.toml`](deny.toml), [`scripts/verify.sh`](scripts/verify.sh), and
[`tools_rs/fdai-xtask/`](tools_rs/fdai-xtask/):

- `make lint` (`cargo check --workspace --locked`): enforces strict workspace lints including
  `unsafe_code = "forbid"` and `clippy::{all, unwrap_used, expect_used, panic, todo} = "deny"`.
- `make gates` (`fdai-xtask verify`, `check-migrations`, `check-hygiene`): enforces Zero-Python
  active source boundaries, hexagonal isolation of `crates/core/fdai-domain-core`, SQL migration
  parity across `migrations/` and `migrations/0000_execution_order.json`, and workspace hygiene.
- `make test` (`cargo test --workspace --locked`): runs unit and integration tests across all 28
  Rust workspace crates. Use `cargo test -p <crate-name>` for focused development checks.

### Docs are code

The
[docs-first / docs-after rule](.github/instructions/coding-conventions.instructions.md#documentation-workflow)
is enforced: every code change that touches behavior, a public
interface, a DI seam, a config key, or a schema updates the affected
doc in the same PR. Bilingual pairs (`foo.md` + `foo-ko.md` under
`docs/**/` and root `README.md`) keep matching `translation_source_sha`
(`git hash-object <en.md>`) and `translation_revised` metadata in the Korean sibling, and every
relative Markdown link must pass [`scripts/quality/repository/check-doc-links.sh`](scripts/quality/repository/check-doc-links.sh).
That script also runs `fdai-xtask check-doc-anchors`, which fails when a `#section` does not exist in
the target document. The `pre-push` gate and CI run the same section check.

### Optional: dev stack

The Postgres (pgvector) + Redpanda dev stack is not required for pure
unit tests. Bring it up only when you want to exercise the PostgreSQL
adapter (`crates/adapters/fdai-adapter-postgres`), migrations, or live
Console v1 queries (`FDAI_DATABASE_URL`):

```bash
make dev-up                       # starts docker-compose (PostgreSQL 5432/5433, Redpanda 19092, ClamAV 3310)
export FDAI_DATABASE_URL=postgresql://fdai:fdai@127.0.0.1:5432/fdai
make test
make dev-down                     # stops (volumes preserved)
```

## Planning and tracking work

Planning happens in GitHub issues; the
[FDAI delivery board](https://github.com/users/dotnetpower/projects/7) is the single view over
them. The issue body, labels, comments, and open or closed state are authoritative. The board is a
best-effort execution projection and never a prerequisite for local investigation, implementation,
focused validation, commit, push, or CI. Every repository issue is added to
the board automatically, so an issue that is not on the board is synchronization drift to repair,
not a reason to stop delivery.

### Work item hierarchy

| Level | Label | Size | Owns |
|-------|-------|------|------|
| Epic | `type:epic` | one or more iterations | an outcome; child stories as GitHub sub-issues |
| Story | `type:story` | one iteration, one maintainer | a user-visible outcome with acceptance criteria |
| Task | `type:task` | one to three days | an implementation unit under a story, or standalone |
| Spike | `type:spike` | an explicit time box | a decision or a document, never shipped behavior |
| Bug | `bug` | whatever the defect costs | a reproduction plus the regression test that pins it |

Link children to their parent through **sub-issues** (`Add sub-issue` on the parent), not a manual
checklist in the body. The board's `Sub-issues progress` field then reports epic progress without
anyone updating it. Keep candidate story lines in an epic until they are scheduled or started;
do not pre-create the complete roadmap backlog. A story that cannot finish inside one iteration is
an epic that has not been split yet.

### Board columns

| Status | Meaning | Leaves the column when |
|--------|---------|------------------------|
| `Backlog` | accepted, not scheduled | triage assigns a `priority:` and a Size |
| `Ready` | triaged, sized, unblocked | someone explicitly starts the work |
| `In progress` | assigned and actively worked | the exit criteria are satisfied |
| `In review` | exit criteria met, evidence posted | the author or a reviewer confirms |
| `Blocked` | a named external dependency is missing | that dependency clears |
| `Done` | every exit criterion satisfied, issue closed | never |

`Blocked` requires the `blocked` label **and** a comment naming the dependency and who owns it.
"Waiting for a live Azure environment" is `needs-live-azure`, not `blocked`.

### Working agreement

- **Create the durable record before the durable change.** Read-only analysis and reproduction may
  start immediately. Reuse or open an issue before the first task-owned commit or external state
  change. An explicitly requested item may move directly from `Backlog` to `In progress`; `Ready`
  is a queue, not an approval gate.
- **Assignee means accountable owner.** An issue may be assigned while it is in `Backlog` or
  `Ready`. `Status = In progress`, not assignment alone, means work is active.
- **WIP limit is two active outcomes.** Count `Story` and `Bug` items per maintainer. Child `Task`
  items under those outcomes do not consume another outcome slot, so bounded parallel agents can
  work without turning the board into a concurrency lock.
- **Priority is a commitment, not a wish.** `priority:p0` blocks a release, a safety invariant, or
  another maintainer; `priority:p1` is committed to the current or next iteration; `priority:p2`
  and `priority:p3` are not scheduled.
- **A pull request closes its issue.** Write `Closes #<n>` in the PR body; merging moves the board
  item to `Done` automatically. A PR without a linked issue needs a one-line reason in its
  description.
- **Triage weekly.** Anything with an empty `Priority` or the `needs-triage` label is reviewed,
  given a type, a priority, an `area:`, and exit criteria, or closed as `not planned`.
- The board mirrors public issues only. Never put a tenant id, subscription id, resource name,
  endpoint, or secret in an issue, a comment, or a board field
  ([generic-scope.instructions.md](.github/instructions/generic-scope.instructions.md)).

### Non-blocking board operation

Keep the start path short. The hard issue contract is an outcome, an `area:`, one work type, and
observable Exit criteria. Priority, Size, Iteration, Quarter, Team, parent linkage, and a successful
Project API call are planning metadata that may be completed during triage.

Use the local helper for bounded Project updates:

```bash
python3 scripts/automation/project-board.py start <issue-number>
python3 scripts/automation/project-board.py sync
python3 scripts/automation/project-board.py sync --apply
```

`start` assigns the current maintainer and attempts to set `Status = In progress`, `Work type`, and
`Priority`. `sync` previews drift. `sync --apply` derives lifecycle-owned status from the issue and
copies canonical type and priority labels into Project fields. GitHub and Project failures emit a
warning and return success by default so local work continues. Use `--strict` only for a dedicated
board-health check. Never call the helper from pre-commit, pre-push, CI, or a test gate.

If GitHub is unavailable, continue local investigation, implementation, focused validation, and
task-owned commits. Record the deferred synchronization in the completion report and retry it when
GitHub returns. A security finding remains the exception: use the private advisory path and never
create a public tracking issue.

### Delivery milestones

Milestones are the release axis. Each one names an outcome and the evidence that closes it, and
each is measured against a machine-readable source rather than a status opinion.

| Milestone | Due | Outcome | Closes when |
|-----------|-----|---------|-------------|
| M1 - Evidence spine | 2026-08-31 | measurement becomes claimable | the SRE capability pack is complete and the recorded baseline is claim-eligible |
| M2 - Authority spine | 2026-09-30 | promotion becomes possible | the shared safeguard contract, A3-E authority, and the isolated executor are in place |
| M3 - Closure | 2026-10-30 | every capability carries a verdict | all coverage cells, all constitutional requirements, and every workflow promotion decision are closed |

Work is organized into four lanes that run in parallel through every milestone rather than in
sequence: **Evidence** (scenario coverage and baselines), **Authority** (safety contracts and
promotion), **Integration** (service decomposition and adapters), and **Experience** (console,
builder, and documentation). Each milestone has one epic per lane, so a slipping lane never blocks
the other three.

Sprints are two weeks and named after the increment they deliver, not numbered abstractly. A
milestone spans two sprints.

### Board fields

`Work type` and `Priority` mirror canonical issue labels. Closed issues project to `Done`; open
`completed` issues project to `In review`; `blocked` projects to `Blocked`; explicit `Ready` and
`In progress` states are preserved. Reopened or otherwise unclassified work returns to `Backlog`.
Project fields never override issue criteria, labels, evidence comments, or issue state.

Size is required only before an item is deliberately queued in `Ready`. `Iteration` applies only
to scheduled stories, tasks, spikes, and bugs. `Quarter`, `Start date`, and `Target date` apply to
epics when they are placed on a roadmap. Leave `Team` empty until real teams exist; use existing
`area:` labels rather than placeholder squads. Keep the Task Board focused on non-epic executable
work, the monthly roadmap on scheduled stories, and the quarterly roadmap on epics.

Issues that predate this scheme were mapped retrospectively: `Priority` came from the `[P0-2]`
style prefix where the title carried one, otherwise from the safety and security labels;
`Size` came from the exit-criteria count, falling back to discussion volume for issues opened
before exit criteria were required. Epics take their dates from the real created and closed
timestamps, and an open epic keeps an empty `Target date` rather than an invented one. Treat those
values as a starting point and correct any that read wrong.

## Opening issues

Issues are English-only project-tracking artifacts (never translated - see
[language.instructions.md](.github/instructions/language.instructions.md)).
Start from the form that matches the work - **Epic**, **User story**, **Bug report**, **Spike**, or
the generic **FDAI work item**. Each form applies its `type:` label and `needs-triage`, and each
one requires exit criteria. The generic work item is the fast path: scope and planned evidence may
be refined after creation without delaying explicitly requested work.
**Always apply at least one domain label** so triage and filtering work; the
catalog uses a `prefix:` convention so related labels group together.

Pick labels along these axes (add as many as apply):

| Group | Labels | When to use |
|-------|--------|-------------|
| `type:` (hierarchy) | `epic`, `story`, `task`, `spike` | the work-item level - applied by the issue form, one is expected |
| `priority:` | `p0`, `p1`, `p2`, `p3` | the scheduling commitment - assigned at triage, one is expected |
| `area:` (subsystem) | `core-engine`, `trust-router`, `rule-catalog`, `risk-gate`, `quality-gate`, `executor`, `deploy-preflight`, `assurance-twin`, `agents`, `operator-console`, `chatops`, `detection`, `infra`, `delivery` | the subsystem the issue touches - **at least one is expected** |
| `tier:` | `T0`, `T1`, `T2` | when the issue is specific to a trust tier |
| `vertical:` | `resilience`, `change-safety`, `cost-governance` | the product vertical it serves |
| safety / governance | `safety-invariant`, `shadow-mode`, `hil`, `security`, `rule-governance` | when a safety or governance concern is central |
| cross-cutting | `i18n`, `csp-neutral`, `discovery-loop`, `needs-live-azure`, `shadow-to-enforce` | translation, provider-neutrality, discovery, or work that needs a live Azure setup / an enforce-promotion gate |
| lifecycle | `needs-triage`, `needs-exit-criteria`, `blocked`, `completed`, `review-needed` | not triaged yet, invalid work-item contract, waiting on a named dependency, all criteria satisfied, or waiting for author/reviewer confirmation |
| nature (built-in) | `bug`, `enhancement`, `documentation`, `question`, `help wanted` | the nature of the work, orthogonal to `type:` |

Guidance:

- A good default is **one `type:` + one `priority:` + one `area:`**; add `tier:` / `vertical:` /
  safety labels when they are central to the issue.
- Use `needs-live-azure` for anything that cannot be validated without a live
  (or emulated) Azure policy / resource setup, so those are easy to batch.
- Do NOT invent one-off labels; extend the catalog with a short PR that also
  updates this table and the label set (`gh label create`).
- Never put customer-identifying values in an issue title, body, or label
  ([generic-scope.instructions.md](.github/instructions/generic-scope.instructions.md)).
- **Exit criteria are required.** Every issue body includes an `## Exit criteria` section with
  one or more observable, binary checkbox items (`- [ ] ...`). State the outcome that proves the
  work is complete, not only the implementation activity. An issue without exit criteria receives
  `needs-exit-criteria` and is not ready for implementation or closure.

Do NOT open a public issue for a security finding - see
[Reporting security issues](#reporting-security-issues) below.

## Working on issues

Every issue MUST end up with a trail of what happened to it. Two rules apply
whenever you act on an issue (writing code, investigating, or just reviewing):

- **Always comment (MUST).** When an issue is worked on or reviewed, add a
  comment describing what was done or found - the change, the files touched,
  the outcome, or why no change was needed. This holds even when the answer is
  "already implemented" or "will not fix". An issue that was acted on but
  carries no explanatory comment is incomplete. Comments are English-only,
  like every other issue field, and never carry customer-identifying values.
- **`review-needed` on others' issues (MUST).** When you address an issue that
  was **registered by someone other than the acting maintainer**, apply the
  `review-needed` label so the original author (or another maintainer) does a
  confirmation pass before it is closed. Do not self-close another person's
  issue silently. For an issue you opened yourself, the label is optional -
  close it directly once the comment trail shows it is done.
- **Residual work keeps the issue open (MUST).** Compare the implementation and verification
  evidence against every exit criterion. If any criterion remains unsatisfied, comment with the
  exact residual work and keep the issue open. Do not use `completed` for partial delivery.
- **Completed means evidenced and closable (MUST).** When every exit criterion is satisfied, add
  an English completion comment, apply `completed`, and close the issue only when no residual work
  remains. Use GitHub's `not planned` state plus an explanatory comment for `wontfix`, duplicate,
  or invalid closure; those outcomes do not receive `completed`.
- **Reopen resets completion (MUST).** Remove `completed` when an issue is reopened. Reapply it only
  after the current exit criteria are satisfied again.

These rules are enforced by the issue form, the lifecycle workflow, reviewer judgment, and agent
discipline.
Use `gh issue comment <n>`, `gh issue edit <n> --add-label completed`, and
`gh issue edit <n> --add-label review-needed` as applicable.

## Pull requests

Follow the
[`.github/PULL_REQUEST_TEMPLATE`](.github/PULL_REQUEST_TEMPLATE); it
enumerates the safety-mode declaration (shadow vs enforce), the four
safety invariants (stop-condition / rollback / blast-radius / audit),
and the docs-updated checkbox.

Commit format is Conventional Commits
(`type(scope): summary`, e.g. `feat(risk-gate): add prod-guard axis`);
CI does not enforce the format but reviewers will nudge you toward it.

## Reporting security issues

Do NOT open a public issue for a security finding. See the SECURITY
posture in
[`.github/instructions/coding-conventions.instructions.md § Safety`](.github/instructions/coding-conventions.instructions.md#safety)
and email the maintainer listed in
[LICENSE](LICENSE) / `Cargo.toml` `[project].authors`.

## License

FDAI ships under MIT (see [LICENSE](LICENSE)); by opening a PR you
agree to license your contribution under the same terms.
