---
description: Agent stewardship + handover map rules for the config and core module.
applyTo: "config/agent-stewardship.yaml,services/core-control-plane/src/fdai/core/stewardship/**"
---

# Agent Stewardship - Handover Map Contract

Normative rules for editing `config/agent-stewardship.yaml` and any file under
`services/core-control-plane/src/fdai/core/stewardship/**`. The design of record is
[../../docs/roadmap/interfaces/agent-stewardship-and-handover.md](../../docs/roadmap/interfaces/agent-stewardship-and-handover.md).
Related: [agent-pantheon.instructions.md](agent-pantheon.instructions.md)
(the fork-locked role bindings this overlay must not touch),
[coding-conventions.instructions.md](coding-conventions.instructions.md),
[language.instructions.md](language.instructions.md).

RFC 2119 keywords apply: **MUST** / **MUST NOT** are hard gates; **SHOULD** is a
strong default; **MAY** is optional.

## 1. It is an overlay, not an authorization surface (MUST)

- Stewardship maps humans to agents for **accountability and notification only**.
  It MUST NOT change or restate any pantheon `ActionType` role binding. The five
  fork-locked fields (`initiators`, `judge`, `executor`, `approver`, `auditor`)
  live only in the ontology. The stewardship config MUST NOT contain a top-level
  key named any of those. No check rejects one today, so look for these names in the diff.
- A steward is never granted the executor Managed Identity, an approval
  capability, or any RBAC role by virtue of being a steward. RBAC
  ([user-rbac-and-identity.md](../../docs/roadmap/interfaces/user-rbac-and-identity.md))
  is a separate, independently-resolved axis.

## 2. The 15-agent set is fixed (MUST)

- The `agents:` block MUST name **exactly** the 15 pantheon members, spelled
  exactly. No check compares the names today: compare the block with the agents in
  `crates/core/fdai-agents/src/spec.rs` by hand.

## 3. Steward and maintainer shape (MUST)

- Every agent MUST have at least one `accountable` steward **or** an
  `accept_autonomous` block with a non-empty `reason`. An agent with neither is
  rejected.
- A steward subject is `kind: user | group` + a UUID-shaped Entra objectId +
  `responsibility: accountable | informed`. Schema v2 also requires accountable
  subjects to declare `duty: primary | backup | escalation`; informed subjects
  never declare a duty. Both `user` and `group` subjects are allowed; a `group`
  is expanded best-effort through the injected
  `GroupMembershipProvider` and never blocks the control loop.
- Schema v1 remains readable during migration: the first accountable subject is
  derived as primary and later accountable subjects as backups. It emits
  `duty_derived` and, when needed, `backup_missing` findings. New maps use v2;
  v2 requires a primary plus a distinct backup or escalation subject.
- There MUST be at least **1** maintainer (fail-fast). Exactly 1 is a warning;
  **2** are recommended. The maintainer set is the final escalation for any agent
  with no live steward.

## 4. Customer-agnostic placeholders (MUST)

- Upstream ships every objectId as the all-zero placeholder. A fork MUST replace
  them with real Entra ids. The runtime does not read `FDAI_STEWARDSHIP_REQUIRE_BINDINGS` today, and no
  check finds a leftover placeholder in a fork or a real GUID upstream, so look for both by hand. Never commit a real tenant objectId to this repo.

## 5. Core-module discipline (MUST)

- `core/stewardship/**` stays CSP-neutral: no cloud SDK, no HTTP client, no
  `fdai.delivery` import. Graph access sits
  behind the `IdentityDirectory` / `GroupMembershipProvider` Protocols, which are
  **async** (network I/O seams) and injected at the composition root.
- Keep the SRP split: `names` (data), `model` (dataclasses), `resolver`
  (parse + fail-fast), `coverage` (findings), `escalation` (routing), `directory`
  (seams). A new concern gets its own module, not a bag added to an existing one.

## 6. Change process (MUST)

- **Docs-first / docs-after.** Any change to the config schema, a validation rule,
  a finding code, or a public function MUST update
  `agent-stewardship-and-handover.md` **and** its `-ko.md` in the same change
  (the SHA gate blocks drift).
- Any new fail-fast rule MUST come with a resolver test; any new finding MUST come
  with a coverage test. Before proposing the change complete, run
  `cargo test -p fdai-core-control-plane --lib every_catalog_file_that_the_runtime_reads_parses`.
  It proves only that the config is valid YAML. Check the rules in sections 1 to 4 by hand: their
  checks were removed in the Rust cutover on 2026-12-08.
- A check that did not run is not stewardship validation evidence.
- Editing the shipped `config/agent-stewardship.yaml` in production is a
  governance draft-PR flow (console is read-only); it notifies the affected
  stewards + maintainer and writes a Saga audit entry.
