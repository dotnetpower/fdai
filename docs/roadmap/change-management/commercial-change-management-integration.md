---
title: Commercial-Grade Change Management Integration Plan
description: Architecture, Console v1 menu integration, and Pure-Rust implementation ledger for FDAI Change Management across Phases 0 to 4.
---

# Commercial-Grade Change Management Integration Plan

This document specifies how FDAI incorporates enterprise Change Management capabilities from commercial ITSM platforms (ServiceNow Change Management, Jira Service Management, BMC Helix ITSM) and CloudOps/SRE verification platforms (Harness Continuous Verification, Datadog Change Tracking, PagerDuty Change Intelligence, Azure Resource Graph Change Analysis) without compromising the FDAI Constitution, the 15-agent Pantheon boundaries, or the 8-domain Console information architecture.

## Constitutional Alignment

- **Single Risk Engine**: Multimodal change models (`standard`, `normal`, `emergency`, `unauthorized`) map onto `rule-catalog/risk-classification.yaml` (`A0`..`A4`) and the six-axis RiskGate ceiling. `A4` remains unconditionally denied even for emergency changes or external ITSM approvals.
- **Deterministic Five-Gate Pre-Authority**: Before approval or execution, every change evaluates five fail-closed deterministic gates: `policy_what_if`, `baseline_drift`, `ontology_blast_radius`, `calendar_freeze_conflict`, and `active_incident_hold`.
- **Shadow to Enforce Promotion**: Every `StandardChangeTemplateContract` starts in `shadow` mode (`rule-catalog/standard-changes.yaml`) and qualifies for deterministic auto-approval only after promotion to `enforce` with zero policy escapes and a qualifying Change Success Score.
- **Closed-Loop Verification and Rollback**: Heimdall runs post-execution Continuous Verification (`evaluate_continuous_verification`), Vidar triggers automated rollback on SLO drop, error spike, or drift, and Saga records an immutable Post-Implementation Review (`PostImplementationReviewContract`).

## Console v1 Information Architecture (Zero 9th Rail Menu)

FDAI Console v1 retains its 8 top-level domain menus (`overview`, `operations`, `agents`, `governance`, `evidence`, `settings`, `labs`, `chat`). New capabilities integrate into existing panels first and add only three minimal subpanels (`65 -> 68` panels), preceded by six shared components in `/components`:

1. `/operations/change-requests` (under `provision` hub): Multimodal Change Requests board, 5-gate dry-run evaluation, CV status, and rollback links.
2. `/operations/change-calendar` (under `provision` hub): Maintenance, Freeze, and Blackout windows, ontology conflict warnings, and Unauthorized/Out-of-Band change findings.
3. `/governance/change-policies` (under `blast-radius` hub): Standard Change catalog, freeze and Active Incident Hold rules, CI/CD deployment gating, and bidirectional ITSM bridges.

## Implementation Scope and Ledger

| Phase | Scope | Status | Primary Artifacts |
| :--- | :--- | :--- | :--- |
| Phase 0 | Serde contracts, PostgreSQL schema, Standard Change catalog | Implemented | `crates/contracts/fdai-contracts/src/change_management.rs`, `migrations/0003_change_management.sql`, `migrations/0000_execution_order.json`, `rule-catalog/standard-changes.yaml` |
| Phase 1 | Lifecycle state machine, 5 deterministic gates, freeze/conflict detection, Active Incident Hold, Change Success Score | Implemented | `crates/core/fdai-domain-core/src/change_management.rs` |
| Phase 2 | Component-First 6 shared catalog specimens, `/api/v1/changes/*` Pure-Rust API, 3 minimal subpanels (`68` panels total) | Implemented | `console_rs/templates/components.html`, `console_rs/src/repos/changes.rs`, `console_rs/src/domains/changes.rs`, `console_rs/templates/operations.html`, `console_rs/templates/governance.html` |
| Phase 3 | Heimdall Continuous Verification, Vidar rollback trigger, Unauthorized Change detection, Saga automatic PIR | Implemented | `crates/core/fdai-domain-core/src/change_verification.rs` |
| Phase 4 | Channel-neutral CI/CD Deployment Gating port and ServiceNow/JSM bidirectional ITSM bridge port | Implemented | `crates/ports/fdai-ports/src/change_bridges.rs` |

## Planned Work and the Changes of FDAI

[`change_freeze.rs`](../../../crates/core/fdai-domain-core/src/change_freeze.rs) holds the rules that Core and the Console share:

- **Work in progress**: An approved request during its planned time, or a request that somebody started. Started work that nobody closed counts until one day after its planned end.
- **Changes of FDAI**: A freeze, a blackout, or work in progress on the resource makes Thor wait for the approval of an Owner. When it begins after an approval, Thor asks again. An undo and a practice run never wait.
- **Alerts and incidents**: An alert, its messages, and an incident without a known cause name the maintenance period or the work that covers the resource. Work on one server says nothing about an alert of its whole subscription. No alert is held back, and the work is never reported as the cause.

## Remaining Work

- Connect live outbound HTTP adapters for ServiceNow Table API, Jira Service Management Change API, and GitHub/Azure DevOps/GitLab webhook callbacks behind operator-configured credentials.
- Wire event-bus consumers in `services_rs/core-control-plane` to persist live Azure Resource Graph change receipts directly into `unauthorized_change_finding` and `change_verification_run`.
- Execute live PostgreSQL migration verification and Playwright visual checks against a running local stack when validating an integrated deployment environment.
