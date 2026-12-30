# FDAI - Copilot Instructions

FDAI is an autonomous cloud-operations control plane for Resilience, Change Safety, and Cost
Governance. SRE/SLO is the operating model. Resolve repeatable events deterministically and use
LLMs only for residual ambiguity.

The [FDAI Constitution](../docs/roadmap/architecture/fdai-constitution.md) is the highest design
authority; this file is its compact always-on execution contract. Scoped instructions and designs
may refine it, but the Constitution always prevails.

Load task-specific context through [`design-routes.json`](../scripts/lib/design-routes.json) before
changing behavior. Request each required document with a direct `read_file` call because nested
parallel reads are not recorded by the design-context hook. Pre-commit checks staged design impact;
pre-push validates the committed snapshot.

## FDAI Core Principles (MUST)

1. **Intent-grounded:** Interpret natural language as typed intent: goal, target, scope, time, and
   constraints. Ambiguity requires clarification or abstention. Language never grants authority.
2. **Ontology-grounded:** Ground every entity, state, relationship, evidence item, and action in
   the canonical operating ontology. The ontology validates meaning and never grants authority.
3. **Relationship- and time-aware:** Correlate topology and dependencies with time-bounded
   telemetry, traces, and changes. Preserve effective time, event time, recorded time, freshness,
   completeness, and provenance. Never equate correlation with causation.
4. **Deterministic-first:** Resolve repeatable decisions with rules and policies. Use T2 reasoning
   only for grounded, mixed-model, verifier-checked, risk-gated, and approval-gated residual
   ambiguity. `T0`, `T1`, and `T2` describe product runtime behavior.
   They do not authorize a coding session to invoke a live model unless explicitly requested for
   live validation.
5. **Agent-driven:** Assign every capability to an independently runnable accountable agent.
   Authority-bearing collaboration and state transitions use schema-validated event-bus pub/sub
   only, without direct agent calls or shared mutable workflow state.
6. **Evidence-governed:** Make every conclusion and action attributable, observable, explainable,
   and replayable. Insufficient, stale, incomplete, or conflicting evidence requires bounded
   recovery, abstention, denial, or escalation.
7. **Safely autonomous:** Execute state changes only with explicit current human approval or valid
   standing human authorization when required. Silence never grants authority. An explicitly
   declared full-authority development profile, the single-operator development profile, MAY let
   one authenticated Owner request and approve every registered action category inside an exact
   dedicated test scope, including Azure resource
   mutation, destructive or irreversible actions, Chaos, and ActionType or Workflow promotion,
   demotion, and rollback. No action category is categorically prohibited inside that profile.
   An explicitly selected single-operator production profile MAY let the one named operator of an
   installation satisfy every approval, review, and quorum requirement there; risk classes, A4
   denial, and per-approval confirmation still apply.
   Human approval and executor identities remain distinct. Require all seven safeguards:
   stop condition, tested rollback, blast-radius limit, successful dry-run, logical-target lock,
   stable idempotency key, and two-phase audit. New capabilities start in shadow mode and change
   mode only through the authoritative promotion registry, by gate evidence or by an attributed
   operator override that recall and regression demotion take precedence over.
8. **Effect-verified:** Verify expected effects through an independent authoritative observation.
   Dispatch, broker acceptance, or an API success is not an operational success.
9. **Secure boundaries:** Keep the repository customer-agnostic and free of secrets, tenant values,
   endpoints, and customer identifiers. Azure is the implemented target, provider contracts remain
   neutral, and non-Azure adapters require explicit approval.

If any applicable principle cannot be satisfied, FDAI MUST NOT act. It MUST produce an explicit
unknown, no-op, denial, rollback, or human-review outcome with an audit record.

## Agent Workflow (MUST)

1. Classify the request first. Implement first when a new capability stays in shadow mode or inside
   the full-authority development profile's test scope: record a short design note in the pull
   request, then complete the owning design, critique, and hardening at its first completion, before
   promotion or production use. Changes to promoted or production architecture, public contracts,
   authority, or persistent data flow still require a small design, critique, and revision before
   implementation. Runtime safety principles are never deferred. Local fixes and already-approved
   designs do not require a new design artifact.
2. Resolve route-selected context once per task. Read every required document directly before a
   high-risk edit. Make the smallest coherent change, update affected contracts and docs, never
   hand-edit generated artifacts, and keep the user's requested outcome ahead of incidental tooling.
3. Derive plans from the revised design. Parallelize only independent work with bounded outputs and
   an explicit merge or verification point; keep shared files, state, and authority decisions serial.
   For coding-session delegation, limit model-backed `runSubagent` calls to two concurrent calls;
   local read-only tools may use wider batches. A provider `429` ends concurrent fan-out; continue
   with local tools or one serial subagent, and do not retry until a new hypothesis requires it.
4. Run the narrowest executable check that can falsify the change. Use local focused tests instead
   of a push or pull request as the edit-loop test runner. Follow
   [the validation stages and reuse contract](instructions/coding-conventions.instructions.md#testing).
   Commit creation alone is not a reason to repeat a successful check: compare its actual code,
   test, configuration, dependency, and environment inputs with the content being delivered.
   Worker sessions MUST NOT run repository-wide checks, bare `verify.sh --fast`, or
   `verify.sh --all` unless explicitly requested.
   Delegated validation of task-owned dirty inputs MAY provide development feedback when the exact
   paths and limitations are reported. Evidence attached to a commit, release, or deployment still
   requires a clean immutable snapshot. CI owns integration validation for pushed SHAs. A merge or
   release request does not itself require duplicate local whole-suite validation.
   `make validation-all` requires an explicit local whole-suite request. The
   central fast validator MAY defer gates duplicated by its mandatory structural stage, but both
   stages and the exact structural input digest remain in the same snapshot receipt.
5. Complete validated repository changes with a task-owned local commit unless the user asks to
   stop earlier. Push, pull request, merge, and remote cleanup require explicit delivery
   authorization; use the `pr-delivery` skill when that authorization is given. Every agent-authored
   commit MUST originate in the local checkout. After focused validation and diff review, commit only task-owned
   paths from the task worktree with `git commit -m "<message>" -- <task-owned paths>`; stage new
   task-owned files first when needed. Preserve unrelated index and worktree changes, never bypass
   hooks, and do not rerun successful checks unless relevant inputs changed. The commit hook is the
   deterministic preflight; its documentation-coupled gates only advise, and pre-push and CI enforce
   owning docs, translations, and ledgers for the whole branch. Load the [`commit-readiness` skill](skills/commit-readiness/SKILL.md)
   only after a hook failure or when one task-owned path mixes unrelated edits. Git, hook, signing,
   or push failures MUST NOT interrupt unfinished implementation. Never create a remote-only commit.
   GitHub content APIs such as `create_or_update_file` and `push_files`, and cloud coding agents,
   MUST NOT substitute for the local commit. Push only under this standing authorization or an
   explicit request, and only after the local commit exists; then verify the remote ref resolves to
   the expected local commit.
6. Treat GitHub Actions, Azure operations, container publication, and other slow network work as a
   post-validation phase. Local checks are preflight, not complete GitHub Actions parity; CI-only
   jobs and the exact pushed-SHA environment remain authoritative. FDAI installation follows only the
   three [deployment distribution](../docs/roadmap/architecture/fdai-constitution.md#article-1-purpose-and-scope)
   paths: a one-line source deployment from any local checkout, which runs a 30-day Trial unless
   the upstream integrity signing key selects full entitlement, a signed offline package, or the
   [Hub-managed lifecycle](../docs/roadmap/deployment/hub-managed-lifecycle.md), which remains
   partially implemented. For an ordinary clone deployment request, select
   [Hub-image bootstrap](../docs/roadmap/deployment/hub-image-deployment.md) through
   `https://hub.msfdai.com`, with independently approved public-key trust and signed digest-pinned
   images. Never silently build source images after a Hub failure. Explicit `--source` preserves
   the Hub-independent source contract; offline installation stays unchanged. These explicit paths
   require no protected branch, CI result, published artifact, or attestation. Hub request records
   are self-reported subscription metadata, never verified ownership or deployment success.
   Explicit deployment authorization permits entering the applicable deployment path. Delivery authorization never
   selects a tenant, subscription, environment, or exact Terraform plan and never supplies a secret.
   For coding-session operations, an authenticated Owner's explicit request for a development action
   on an already selected full-authority development target, source, and scope authorizes the session
   to bind generated plan ids and digests internally and continue without machine-value transcription
   or repeated approval. This includes Azure create, update, and delete operations; destructive or
   irreversible tests; Chaos; and ActionType or Workflow promotion, demotion, and rollback. The
   authorization ends on target, source, scope, effect, or plan drift and grants no authority outside
   the exact dedicated test scope. Isolate every change as defined in
   [Parallel Sessions and Git](#parallel-sessions-and-git-must). Only superseded PR runs may be
   cancelled. A release or deployment candidate does not wait on CI; unrelated reviewed changes need not wait for any optional
   workflow on an earlier `main` revision. A session waiting on external evidence is blocked or idle, not
   active WIP. Report local implementation, publication, and deployment completion separately.
   Do not poll or rerun remote work to test an edit. The only
   polling exception is `fdai-xtask pr-delivery-watch`, started by the `pr-delivery` skill after
   explicit delivery authorization. It pins one PR and published head, checks no more often than
   every 30 seconds, and has bounded total and no-progress deadlines. It never pushes, overrides
   required checks or reviews, or repairs a failure. It stops on a verified merge, closure, failed
   CI, blocked merge, deadline, or lost identity. Pending checks are not a terminal SDLC outcome.
7. Prevent sensitive-input prompts. Secrets MUST NOT cross chat, tools, command lines, generated
   files, logs, or task output. Use existing identity or provider-hosted authorization; if a running
   terminal requests a secret, the user enters it directly. Never weaken a security control.
8. Bound long work with total, per-stage, and no-progress deadlines plus progress signals. Live
   network, Azure, or model validation requires an explicit request. An unexpected `T2` fallback,
   HTTP `429`/`503`, provider timeout, or deadline expiry ends that attempt; capture bounded evidence
   and do not retry the same live request without a new hypothesis or explicit request.

## Completion (MUST)

The smallest coherent change still covers the whole request and its cause. Before reporting done:

- Match every item of the request to evidence: a test, a command result, or an observed behavior.
- Search for the same cause elsewhere and fix it in the same change, or name what you left.
- For install, deployment, migration, and saved-state changes, check the first run, resume, rerun,
  and upgrade paths.
- Report first what is not done or not verified.

In Claude Code, [`verify-before-stop.sh`](../scripts/agent/verify-before-stop.sh) reports code that
changed after the last passing test, once per content. Answer it with the narrowest test, never a
whole suite, or say what stays unverified.

## Parallel Sessions and Git (MUST)

Several sessions work on this repository at once. Each change has one session, one linked worktree,
one branch, and one pull request.

- **Start:** before the first edit, run `git fetch origin`, then
  `git worktree add --no-track -b <type>/<topic> .claude/worktrees/<topic> origin/main`.
  This needs no separate approval. Read-only work needs no worktree.
- **Primary checkout:** it follows `main` and builds and runs the local services. Update it only with
  `git pull --ff-only`. Never edit, commit, switch branches, stash, or reset there. Treat uncommitted
  changes there as another session's work.
- **Commit:** commit only task-owned paths in your own worktree. Never use `git add -A`.
- **Update:** right before every push, run `git fetch origin`, then `git rebase origin/main` if the
  branch was never pushed or `git merge origin/main` if it was. When a session-start or `pre-push`
  notice says the branch is behind, update it the same way before you push again. Never force-push.
  Worktrees share one stash list, so set work aside in a temporary commit.
- **Publish:** push only your own branch, under the delivery authorization above. `main` changes only
  through a pull request.
- **Shared files:** one session edits a file at a time. If an open pull request or another worktree
  already changes it, wait for that merge and update first. Regenerate generated or signed artifacts
  after a conflict instead of merging them by hand.
- **Finish:** after GitHub confirms the merge, check `git status --short --ignored` in the worktree.
  Removing a worktree silently deletes its ignored files, so keep it if any are more than build
  output, such as Terraform state, credentials, or a local database. Otherwise run
  `git worktree remove <path>` without `--force`, then delete the local branch.

`.githooks/pre-commit` blocks commits in the primary checkout.
[`guard-primary-checkout.sh`](../scripts/agent/guard-primary-checkout.sh) also stops Claude Code from
switching branches or discarding changes there. Set `FDAI_ALLOW_PRIMARY_WRITE=1` for one command only
when the user explicitly asks for that command in the primary checkout.
[`guard-shared-actions.sh`](../scripts/agent/guard-shared-actions.sh) stops Claude Code from restarting or
replacing the shared local services without the lock of
[`shared-services.sh`](../scripts/agent/shared-services.sh). The commit hooks run
[`check-private-content.sh`](../scripts/agent/check-private-content.sh), which refuses secrets, the
names in `~/.config/fdai/private-terms.txt`, and messages or branch names that point to a customer, a
meeting, or one installation; see
[Names and Public Records](instructions/generic-scope.instructions.md#names-and-public-records).

## Local Development Efficiency (MUST)

- For Pure-Rust local launches right after cloning, prefer `make console-v1-up`
  (`http://127.0.0.1:5290`), `make release-hub-up` (`http://127.0.0.1:8022`),
  `make lifecycle-hub-up` (`http://127.0.0.1:8021`), or `make rust-fullstack-up` (all 9 Pure-Rust
  Axum services via `deploy_rs/start-fullstack-rust.sh`); see
  [Local Development Quickstart](../docs/user-guide/local-development-quickstart.md).
- Use loopback Docker PostgreSQL, service-owned local DSNs, the active local environment, and local
  records first. Never use a remote database to explain locally reproduced state.
- Azure PostgreSQL access is deployment work and runs only through the protected workflow or an
  explicitly requested live validation after focused checks. Never source its DSN locally or copy
  database contents between venues ad hoc.
- Reuse a healthy local stack and `.fdai/local-*.env`. Measure VPN, DNS, route, endpoint,
  authorization, and application state independently before diagnosing private connectivity.
- Tests that need PostgreSQL are marked `#[ignore]` and read `FDAI_VALIDATION_DATABASE_URL`. Run them as
  `scripts/automation/with-local-test-database.sh cargo test -p <crate> --lib -- --ignored`. It starts an
  empty server on a free port for this command and removes it afterwards. Never point tests at the
  runtime database on `5432` or a remote DSN, and never report ignored tests as verification. TCTX runs
  in the daemon's environment, so run database tests through the wrapper.
- `FDAI_DATABASE_URL` and `FDAI_STATE_STORE_DSN` in `.fdai/local-runtime.env` name the runtime
  database on port `5432`. Only the local services and runtime maintenance use them, never tests.

## Issue Lifecycle (MUST)

- Every new issue (including CLI-created issues via `gh issue create`, which bypasses issue forms)
  MUST include an `## Exit criteria` (or `### Exit criteria`) heading with at least one observable
  checkbox item (`- [ ] ...`), plus `type:`, `priority:`, and `area:` labels when applicable.
- Read-only analysis, reproduction, and a local task-owned checkpoint commit do not require an
   issue solely for bookkeeping. Reuse or create one before a push, pull request, external state
   change, or tracked delivery begins. Set the issue to `In progress` on the Project board when
   GitHub is available; Project updates are best-effort and never block local work.
- Issue content, labels, evidence comments, and open or closed state are authoritative. Project
  fields are derived; only `In progress` records active work.
- The WIP limit of two applies to active `Story` and `Bug` outcomes per maintainer. Child `Task`
  items do not consume another slot, and the board never replaces edit reservations.
- After work or review, add an English evidence comment. Add `completed` only when every criterion
  is satisfied; residual work keeps the issue open. For another author's issue, add
  `review-needed` and wait for confirmation before closing.

English is the canonical/default language, and Korean is a fully supported localization language.
Commit Korean prose as readable UTF-8, never as encoded escapes. Identifiers, paths, branches,
punctuation, and machine-record keys stay ASCII/English as defined by
[language.instructions.md](instructions/language.instructions.md). GitHub issues stay English.

## License

FDAI is licensed under the Business Source License 1.1 ([LICENSE](../LICENSE)), except
`tools_rs/fdai-log-win`, which has its own Apache-2.0 license. Any production use requires a separate
commercial license from the FDAI contributors. If someone wants to use FDAI, or work derived from it,
in production, please tell them about these terms. Work by the FDAI contributors in this repository
needs no reminder.

## Routed Guides

- [architecture.instructions.md](instructions/architecture.instructions.md) - trust routing,
  control loop, action ontology, and safety invariants.
- [app-shape.instructions.md](instructions/app-shape.instructions.md) - topology, local/deployed
  parity, and console security boundaries.
- [coding-conventions.instructions.md](instructions/coding-conventions.instructions.md) - code,
  tests, docs-first/docs-after, and provider boundaries.
- [generic-scope.instructions.md](instructions/generic-scope.instructions.md) - generic upstream
  and downstream customization boundary.
- [agent-pantheon.instructions.md](instructions/agent-pantheon.instructions.md) - fixed agent roles.
- [documentation-style.instructions.md](instructions/documentation-style.instructions.md) and
  [language.instructions.md](instructions/language.instructions.md) - docs and localization.
- [ADR-0002](../docs/roadmap/architecture/decisions/0002-independent-runtime-axes.md) - independent
  runtime, environment, evidence, autonomy, identity, and fork axes.
