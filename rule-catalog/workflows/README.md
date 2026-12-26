# Workflow catalog

Catalog-as-code business processes. Each YAML here is one `Workflow`: an
ordered list of steps, every step referencing one ontology `ActionType`,
plus a trigger, a promotion gate, and a default mode.

- **Schema:** [`packages/service-contracts/src/fdai_service_contracts/schemas/workflow/1.0.0.json`](../../crates/contracts/fdai-contracts/src/)
- **Loader:** [`services/core-control-plane/src/fdai/rule_catalog/schema/workflow.py`](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/services_rs/core-control-plane/src/migrated/fdai/rule_catalog/schema/workflow.rs)
- **Design:** [`docs/roadmap/decisioning/process-automation.md`](../../docs/roadmap/decisioning/process-automation.md)
- **Reference workflows (prose + sequence diagrams):** [`docs/roadmap/agents/agent-workflows.md`](../../docs/roadmap/agents/agent-workflows.md)

## Rules

- Every `action_type_ref` and `compensated_by` MUST resolve to an
  `ActionType` name under [`../action-types/`](../action-types/). A typo
  fails at load, not at first dispatch.
- Every upstream Workflow MUST set `default_mode: shadow`. Promotion to
  enforce is a separate gated governance PR.
- A Workflow never declares a new mutation primitive. A missing capability
  is an upstream `ActionType` PR, not an inline step body.
- Steps are dispatched one at a time through the same control loop
  (`ActionType` -> risk-gate -> executor -> audit); there is no side
  channel and no direct executor call.
- `gate_ref: change-window.active` reads the target's reviewed `ChangeWindow`
  at the Process evaluation time. Missing, frozen, quiet, malformed, or
  truncated evidence blocks the gate.
