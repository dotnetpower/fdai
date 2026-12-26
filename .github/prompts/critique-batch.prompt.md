---
mode: agent
description: One critique -> harden -> verify batch on a safety-core module.
---

# /critique-batch - one focused critique + harden cycle

Do one honest bug-finding batch on a safety-core module. **One batch =
one focused change + one commit.** Follow the
[coding-hardening loop](../skills/coding-hardening/SKILL.md) and the authoritative
[Testing contract](../instructions/coding-conventions.instructions.md#testing).

## Priority modules (safety core, >= 90% coverage floor)

Pick one that has NOT already been hardened this session:

- `crates/core/fdai-agents/src/judge.rs` (what a signal may lead to)
- `crates/core/fdai-agents/src/change.rs`, `readiness.rs`, and `promotion.rs`
- `services_rs/isolated-executor/src/` (execution, undo, and target locks)
- `services_rs/core-control-plane/src/agent_runtime/store.rs` (event log and redelivery)
- `services_rs/core-control-plane/src/agent_runtime/agents/forseti.rs` (Judge)
- `services_rs/core-control-plane/src/agent_runtime/agents/people.rs` (Var, Approver)
- `services_rs/core-control-plane/src/agent_runtime/agents/thor.rs` (Responder)

## Steps

1. Read the module and its neighbors.
2. **Critique honestly**: list real bugs, missing safety invariants
   (stop condition / rollback / blast radius / audit), off-by-one, race
   or ordering hazards, fail-open branches. **Do not fabricate.** If no
   real defect is found, say so and pick a different module. Recording
   "false-positive after re-verification" is a legitimate outcome.
3. **Harden**: fix ONE finding. Do not blend unrelated fixes.
4. **Verify**:
   - Run `cargo test -p <crate> <module>` for the completed logical batch. If coverage is at risk,
     follow the skill's coverage recipe.
     Reuse an existing pass when its relevant inputs are unchanged.
   - Safety-core property tests must still pass unchanged.
5. **Docs-first / docs-after**: if behavior, DI seam, config key, or a
   schema changed, update the affected docs (English + `-ko.md`) in the
   same commit.
6. Per-file `git add`, then `fix(<scope>): ...` or `harden(<scope>): ...`.

## Guardrails

- **Fail closed**: ambiguity / verification failure / unexpected error
  MUST abstain or HIL, never auto-change. No empty catch, no bare
  except. Errors carry context.
- **No defensive code for impossible states**: validate at boundaries
  only; if the type system already excludes the state, do not add a
  guard. See the `lock.py::snapshot()` false-positive lesson in
  `/memories/repo/coding-ability.md`.
- **Agent code = pantheon rules**: any file under `services_rs/core-control-plane/src/**`
  MUST follow the fork-locked role bindings (executor / judge /
  approver / auditor / initiators). See
  `.github/instructions/agent-pantheon.instructions.md`.
- **Async seams**: EventBus / StateStore / SecretProvider /
  WorkloadIdentity / Inventory are `async`. SchemaRegistry /
  ContractValidator / ConfigProvider are sync. Do not flip either.
- **customer-agnostic** at all times. No real sub / tenant / customer /
  endpoint strings.

## When to stop

- One finding hardened, gates green, commit landed -> stop this batch.
  Return control to the caller. The caller can immediately invoke
  another `/critique-batch`.
