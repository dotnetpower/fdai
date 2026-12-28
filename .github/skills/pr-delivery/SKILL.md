---
name: pr-delivery
description: "Complete and continuously monitor an explicitly authorized FDAI code delivery through commit, push, pull request handling, CI remediation, protected merge, and safe local topic-branch cleanup. Use when the operator asks to commit and push, publish completed work, land a change, monitor until success, merge a PR, or handle a PR through completion."
argument-hint: "Optional: PR number, issue number, or requested stopping point"
---

# Pull Request Delivery

Complete the repository delivery lifecycle instead of stopping after a branch push. This skill
coordinates the existing commit, sync, create/update PR, CI diagnosis, and merge workflows; it does
not replace their safety checks.

## Authorization contract

An unqualified request to `commit and push`, `publish`, `deliver`, or `land` completed work
authorizes the normal repository path through:

1. a task-owned local commit;
2. a non-force push to a topic branch;
3. creation or update of the pull request;
4. handling of deterministic CI failures and actionable review findings within the original scope;
5. protected merge when every required check and review permits it; and
6. cleanup of the merged task worktree and local topic branch.

A delivery request includes creating a task-owned worktree and PR branch without a separate approval
prompt. Never create or switch branches in the primary checkout; see
[Parallel Sessions and Git](../../copilot-instructions.md#parallel-sessions-and-git-must).

A request explicitly limited to `commit only`, `push only`, `open a PR`, or `do not merge` stops at
that boundary. Delivery authorization never implies deployment, release, live Azure access, secret
access, an admin bypass, or a force-push.

## Local-first CI budget

GitHub Actions is final exact-SHA integration evidence, not an edit-loop test runner. One coherent
delivery should normally consume one workflow attempt.

- Right before every push, not only the first one, fetch the intended base. Rebase onto it if the
  branch was never pushed; otherwise merge it, because a rebase would require a force-push. `main`
  often moves several times during one task, so an update from the start of the session is not
  enough. Do not knowingly publish a behind branch and spend a workflow attempt discovering an
  avoidable merge conflict.
- Build the local validation plan from the final committed diff and its design routes. Run the
  owning focused tests, and every required official generator and artifact-equality check. When the
  already-passing focused tests do not cover the complete diff, run `cargo test -p <crate>` for the
  crates that `cargo run -p fdai-xtask -- affected-crates --base <base> --head HEAD` lists.
- Run the local fast and CI-enforced structural parity checks before publication:

  ```bash
  cargo run -p fdai-xtask -- pre-push
  bash scripts/quality/repository/check-doc-links.sh
  ```

  Use a clean immutable candidate. If an applicable check is genuinely CI-only, record that
  limitation instead of manufacturing a local pass.
- Freeze the candidate after this preflight. Related, already-authorized increments that share one
  owner, risk boundary, and validation plan MAY use one bounded PR rather than separate pushes;
  unrelated, authority-changing, deployment, or release changes remain separate.
- A second workflow attempt is exceptional. Use it only after an exact failed-attempt diagnosis,
  an actionable review change, or unavoidable post-push base drift. Fix deterministic failures
  locally, add or extend the local regression/gate that would have caught them, collect the complete
  bounded repair, and push once. Never rerun or push speculative changes to see what CI says.

## Procedure

1. **Freeze the delivery scope.** Record the task-owned paths, current commit, topic branch, base
   branch, linked issue, and unrelated worktree changes. Preserve unrelated staged and unstaged
   edits. If no issue exists, create one with an `## Exit criteria` heading and at least one
   observable `- [ ]` checkbox item (plus `type:`, `priority:`, and `area:` labels when applicable)
   before the first push or PR so the issue lifecycle contract passes cleanly.
2. **Validate and commit locally.** Reuse unchanged focused evidence, review the task-owned diff,
   and commit with an explicit pathspec. Apply the local-first CI budget to the final candidate
   after synchronizing its intended base. Never bypass hooks or substitute a remote-created commit.
3. **Publish exactly.** Push the checked-out topic branch without force, set its upstream when
   needed, and verify that the remote ref resolves to the expected local commit.
4. **Create or update the PR.** Reuse an open PR for the same head branch; otherwise create one
   against the intended base. Include purpose, measured evidence, focused validation, operational
   caveats, and the closing issue reference. Verify the PR head SHA after creation.
5. **Drive the PR to a terminal outcome.**
   - Verify the PR's exact published head, then start the canonical watcher below in an attached
     asynchronous terminal when Merge Queue is unavailable. Do not stop or mark the SDLC delivery
     complete on pending CI, and do not manually enable native auto-merge.
   - The watcher owns bounded observations for that head and requests protected merge only when
     every observed check has passed or skipped and the merge state is clean.
   - If a required check fails, use the `ci-diagnosis` skill on that exact attempt, fix only the
     established cause locally, rerun the narrowest falsifying check, commit, push, and update the
     existing PR. Restart the watcher with the corrected head. Continue
     this bounded diagnose-fix-validate-publish-monitor loop until merge or a genuine blocker.
   - Address actionable review comments within the authorized scope. Escalate ambiguous,
     scope-expanding, security-sensitive, or authority-changing requests instead of guessing.
   - Never use an admin override, dismiss a required review, weaken branch protection, or merge a
     non-green revision.
6. **Verify integration.** Treat the PR as delivered only after GitHub reports it merged and the
   remote base branch contains the resulting merge or squash revision. Do not claim completion
   from a successful branch push or from non-terminal checks.
7. **Clean up the task worktree and branch.** Fetch the base branch, confirm the exact PR head was
   merged, and inspect `git worktree list --porcelain`. Remove the task-owned worktree with
   `git worktree remove <path>`, never `--force`; keep it when it has uncommitted changes or another
   session uses it. Removal silently deletes ignored files, so check `git status --short --ignored`
   first and keep a worktree that holds Terraform state, credentials, or a local database. Delete only the named local topic branch when it is
   not checked out anywhere and has no unpublished commits or task-owned recovery value. A squash
   merge may require explicit branch deletion after GitHub proves the exact head was merged. Never
   delete the current branch, a branch attached to another worktree, or a branch with ambiguous
   ownership. Preserve unrelated dirty files.
8. **Close the evidence loop.** Reconcile the linked issue and report commit SHA, PR, merge result,
   base revision, CI status, and branch-cleanup result separately.

## One-Time Delivery Coordinator

Before publishing a merge-authorized candidate, build the watcher and run its focused regression
tests from the current `fdai-xtask`. Start it only after the PR exists and its head equals the exact
local commit and verified remote head. Run this command in an attached asynchronous terminal:

```bash
cargo run --locked --offline -p fdai-xtask -- pr-delivery-watch \
  <owner/repository> <pr-number> <base-branch> <verified-full-head-sha>
```

The watcher does not modify the checkout or publish another commit. It uses the existing `gh`
identity and prevents a duplicate watcher for the same PR with a lease in the Git common
directory. It observes both check runs and legacy statuses every 30 seconds, for at most two hours
total and 30 minutes without progress. It requests a protected squash merge with an exact-head
precondition only after the workspace CI gates and applicable container aggregate pass, and all
other observed checks pass or skip. It exits zero only after GitHub confirms the merge and reports
the resulting commit on the remote base.

Register the terminal execution as unfinished delivery evidence in the SDLC ledger. Do not query
GitHub alongside the watcher, or return a completion response while it is active. Resume on the
terminal result. Missing or pending checks keep it waiting; a failed check, a changed head,
conflict, required review, existing auto-merge, closure, or a deadline gives a nonzero terminal
result. When the base is behind, reconcile it locally and verify the new head before restarting
the watcher. Never replace the watcher with an inline polling loop.

## Waiting and resumption

GitHub Actions and reviews are external evidence. A failed check, conflict, or behind head returns
control for bounded remediation on the same PR. Report a verified blocker, such as a deadline,
unavailable credential, required review, or scope-expanding repair, rather than retrying
indefinitely. Do not create a replacement PR or silently switch revisions.

## Example

- **Right:** `commit and push` commits only task-owned paths, publishes the topic branch, creates
  or updates its PR, lets the watcher wait for CI before requesting a protected merge, verifies
  the merge, and removes the now-unused task worktree and local topic branch.
- **Wrong:** push the branch, report the task complete, leave no PR, or delete the local branch
  before GitHub proves that its exact head was merged.
