---
name: split-work
description: "Split a large FDAI request into independent tasks with one worktree and branch each, and one task that joins them. Use when a request holds several topics, covers many screens or modules, or the user asks to work in parallel (작업 나누기, 병렬로, 동시에 진행)."
argument-hint: "The large request to split"
---

# Split a large request

1. **Look first.** Run `git worktree list` and `gh pr list`, and read the project memory. Another session
   may already hold part of the request.
2. **Cut by files, not by steps.** Two tasks may run at the same time only when they edit different files.
   Shared parts (common styles, navigation, contracts, message catalogs, migrations) belong to one task,
   and it finishes first.
3. **Write each task down** in a few lines: the result, the files it may edit, what it must not touch, and
   the check that proves it. Name each task by its feature, never by a customer, a meeting or a date. Name
   one task that joins the branches. Only that task updates the shared local services and opens the pull
   request.
4. **Show the split** to the user in a short table and start with the first task. Wait for an answer only
   when the split itself changes what the user gets.
5. **Run it.** Each task gets its own worktree from
   [Parallel Sessions and Git](../../copilot-instructions.md#parallel-sessions-and-git-must).
   - In one session, do the tasks one after another. Use subagents only when the user asked for parallel
     work, at most two at a time, each with `isolation: "worktree"`.
   - For more, give the user one ready prompt per task to paste into a new session. Each prompt stands
     alone, because the new session does not know this conversation.
6. **Join.** Merge one branch at a time and test after each merge, because two branches can break each
   other without a conflict. For Console screens, open every changed screen in a browser. Merge JSON lists
   entry by entry, never by text.
7. **Record** in the project memory which branch holds what, and which are joined.
