---
description: Agent stewardship + handover map rules for the config and its projection.
applyTo: "config/agent-stewardship.yaml,services_rs/core-control-plane/src/catalog_materializer.rs"
---

# Agent Stewardship - Handover Map Contract

Normative rules for editing `config/agent-stewardship.yaml` and the code in
`services_rs/core-control-plane/src/catalog_materializer.rs` that publishes it for the Console. The
design of record is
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
  `accept_autonomous` block with a non-empty `reason`. No check rejects an agent with
  neither today.
- A steward subject is `kind: user | group` + a UUID-shaped Entra objectId +
  `responsibility: accountable | informed`. Schema v2 also requires accountable
  subjects to declare `duty: primary | backup | escalation`; informed subjects
  never declare a duty. Both `user` and `group` subjects are allowed. Nothing expands a
  `group` into its members today.
- New maps use schema v2, which requires a primary plus a distinct backup or escalation
  subject.
- There MUST be at least **1** maintainer; **2** are recommended. No check counts them today. The maintainer set is the final escalation for any agent
  with no live steward.

## 4. Customer-agnostic placeholders (MUST)

- Upstream ships every objectId as the all-zero placeholder. A fork MUST replace
  them with real Entra ids. The runtime does not read `FDAI_STEWARDSHIP_REQUIRE_BINDINGS` today, and no
  check finds a leftover placeholder in a fork or a real GUID upstream, so look for both by hand. Never commit a real tenant objectId to this repo.

## 5. Code discipline (MUST)

- The Rust version only publishes the map to the Console. Coverage findings, escalation, and
  identity checks of the stewards aren't built. Don't write that a check passed when none ran.
- Code that is added for them stays CSP-neutral: no cloud SDK and no HTTP client in a core crate.

## 6. Change process (MUST)

- **Docs-first / docs-after.** Any change to the config schema, a validation rule,
  a finding code, or a public function MUST update
  `agent-stewardship-and-handover.md` **and** its `-ko.md` in the same change
  (the SHA gate blocks drift).
- Any new validation rule or finding MUST come with a test. Before proposing the change complete, run
  `cargo test -p fdai-core-control-plane --lib every_catalog_file_that_the_runtime_reads_parses`.
  It proves only that the config is valid YAML. Check the rules in sections 1 to 4 by hand: their
  checks were removed in the Rust cutover on 2026-12-08.
- A check that did not run is not stewardship validation evidence.
- Editing the shipped `config/agent-stewardship.yaml` in production is a
  governance draft-PR flow (console is read-only); it notifies the affected
  stewards + maintainer and writes a Saga audit entry.
