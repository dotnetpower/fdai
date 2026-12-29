---
name: local-services-update
description: "Put a new build on the shared local FDAI services: Console 5290, Operator 8010, Core 8014. Covers the lock, the backup, the swap, the browser check, and the way back. Use before any restart or program change of these services (5290에 올려줘, 콘솔웹 반영, 로컬 서비스 재시작, 되돌리기)."
argument-hint: "The branch or commit to put on 5290, 8010 or 8014"
---

# Update the shared local services

Every session and the user look at these services, so one session changes them at a time. A hook refuses a
restart, or a new program in the primary checkout's `target/debug`, by a session that does not hold the
lock.

1. **Agree.** The user asked for this update, or the task includes it. The new
   build must contain everything that runs now, also what another session put there an hour ago. Ask for
   it, do not trust a note: `scripts/agent/shared-services.sh status`. If it names a commit that your
   branch lacks, merge that commit before you build.
2. **Build in your worktree**, never in the primary checkout, then test on another port. Without
   `FDAI_CONSOLE_V1_ALLOW_DB_WRITES` the test Console only reads the database:

   ```bash
   cargo build --locked -p fdai-console-v1
   target/debug/fdai-console-v1 --host 127.0.0.1 --port 5299
   ```

   Never start a second Core with the local environment file. Only the service unit keeps it from sending
   real alerts.
3. **Take the lock and the backup** in one step. It copies the programs and the database, and refuses while
   another session holds the lock. Then wait for that session; do not remove its lock. It also refuses when
   your commit lacks the commit of a running program, because the swap would remove that work. Use
   `--replace-anyway` only for a way back that the user agreed to.

   ```bash
   scripts/agent/shared-services.sh begin <short-topic>
   ```

4. **Swap.** Apply new migrations first. Copy each program beside its target and rename it, because a
   running program cannot be overwritten. Then restart only the services that changed, Operator and Core
   before the Console. Console and Operator go together when the chat changed.

   ```bash
   install -m0755 target/debug/fdai-console-v1 "$PRIMARY/target/debug/fdai-console-v1.new"
   mv -f "$PRIMARY/target/debug/fdai-console-v1.new" "$PRIMARY/target/debug/fdai-console-v1"
   systemctl --user restart fdai-console-v1
   ```

5. **Check on the real address**: the services answer, the changed screens, one drawer, one chat question,
   and one screen that you did not change. Read the service log for new errors.
6. **If something is worse, go back first** and look for the cause afterwards. The `README.md` in the backup
   folder lists the steps.
7. **Release the lock** with `scripts/agent/shared-services.sh end`. It records the commit of each
   program that is the build of your worktree; for another one use `note <program> <commit>`. Write the
   running commit and the backup folder in the project memory.
