# EASM Detection Taxonomy and FDAI Coverage Matrix implementation ledger

This delivery ledger preserves reviewable implementation scope, append-only transitions,
and resumable work while the roadmap owner remains focused on normative design.

## Implementation status

### Implementation scope

| Area | State | Evidence | Notes |
|---|---|---|---|
| Domain 10 cloud misconfigurations and 30 subscription attack paths | implemented | `config/subscription-security-attack-paths.json`; `console_rs/src/repos/operations/vulnerability_risk.rs` | Inside-Out Azure ARG coverage (`AP-01`..`AP-30`, `DET-001`..`DET-148`) is active; external view correlation remains open. |
| Domain 5 live CISA KEV and MSRC advisory matching | implemented | `console_rs/src/repos/governance/live_cve_feed.rs` | Live feed sync exists; external banner pre-check matching without OS-backport false promotion remains open. |
| P0 Outside-In detectors (Domains 1, 2, 3, 4, 5 external) | implemented | `crates/contracts/fdai-contracts/src/external_attack_surface.rs`; `crates/core/fdai-domain-core/src/subscription_security_shield/external_attack_surface/triage_and_reconcile.rs` | Canonical 12-domain taxonomy (`EASM-01`..`EASM-12`), 3-tier classification (`ConfirmedCveKev`, `LatentExposureRisk`, `PredictivePreCheckSignal`), KEV-top ROI scoring, multi-port expansion, and Shadow IT / login / VPN / DB / DevOps deterministic triage are implemented and unit-tested. |
| P1 Outside-In detectors (Domains 6, 7, 8, 9 external) | implemented | `crates/core/fdai-domain-core/src/subscription_security_shield/external_attack_surface/{triage_and_reconcile.rs,collectors.rs}`; `console_rs/src/repos/operations/easm_live_poller.rs`; `console_rs/tests/easm_live_e2e.rs` | Deterministic header-gap, weak-TLS/expiring-cert, dangling-CNAME, SPF/DMARC/DKIM, masked public JS secret scanner, and SSRF-guarded async CT-log polling transport are implemented and tested; deployed external-network polling receipts remain open. |
| P2 Outside-In detectors (Domains 11, 12 external) | implemented | `crates/core/fdai-domain-core/src/subscription_security_shield/external_attack_surface/{triage_and_reconcile.rs,collectors.rs}`; `console_rs/src/repos/operations/easm_live_poller.rs`; `console_rs/tests/easm_live_e2e.rs` | IoT/OT industrial port detection (`102`, `502`, `1883`, `8883`, `20000`, `47808`), BYOK/EoC JSON normalizer, and async IP reputation / EoC HTTP polling transport are implemented and loopback E2E-tested; deployed external feed receipts remain open. |

### Implementation history

| Date | State | Change | Evidence | Remaining |
|---|---|---|---|---|
| 2026-12-15 | not-started | Created 12-domain EASM detection taxonomy owner document and implementation ledger; mapped existing Inside-Out capabilities against Outside-In P0/P1/P2 rollout priorities. | `current change`: `docs/roadmap/operations/easm-detection-taxonomy.md`, `docs/roadmap/operations/easm-detection-taxonomy-ko.md`, `docs/roadmap-implementation/operations/easm-detection-taxonomy.md`; doc-link and translation parity checks. | Implement P0, P1, and P2 Outside-In deterministic rules and ontology mappings. |
| 2026-12-15 | in-progress | Implemented canonical 12-domain taxonomy (`EasmDetectionDomain`), strict 3-tier classification (`EasmFindingTier`), P0/P1/P2 deterministic triage engine with multi-port expansion and KEV-first ROI prioritization. | `current change`: `crates/contracts/fdai-contracts/src/external_attack_surface.rs`, `crates/core/fdai-domain-core/src/subscription_security_shield/external_attack_surface/triage_and_reconcile.rs`; `test-context` unit tests (6/6 passed). | Implement live P1 DNS/email/JS collectors and live P2 reputation/EoC connectors. |

| 2026-12-15 | in-progress | Added deterministic P1 external hygiene collectors (dangling CNAME, SPF/DMARC/DKIM, masked public JS secret scanning) and P2 Tier 2 IP reputation / Evidence of Compromise (EoC) normalizer in `collectors.rs` with hardened short-secret redaction and passing unit tests. | `current change`: `crates/core/fdai-domain-core/src/subscription_security_shield/external_attack_surface/collectors.rs`; `test-context` unit tests (12/12 passed). | Attach live scheduled network collectors and live reputation feed transport validation. |
| 2026-12-15 | implemented | Wired async HTTP polling transport (`poll_ct_log_endpoint_async`, `poll_ip_reputation_eoc_endpoint_async`) in `console_rs/src/repos/operations/easm_live_poller.rs` with redirect blocking, port/allowlist hardening, and loopback E2E tests. | `current change`: `console_rs/src/repos/operations/easm_live_poller.rs`, `console_rs/tests/easm_live_e2e.rs`; `test-context` `easm_live_e2e` (2/2 passed). | Record live external feed validation receipts in a deployed environment. |

### Remaining work

- [x] Register canonical rule IDs and 3-tier classification mappings (`confirmed` CVE/KEV vs `latent` exposure risk vs `predictive` pre-check signal) for all P0 Outside-In domains (1-5) with deterministic fixture tests (`fdai-contracts::external_attack_surface` + `triage_and_reconcile.rs`).
- [x] Implement deterministic P1 external hygiene evaluators for DNS/dangling CNAME, email auth (SPF/DMARC/DKIM), and masked public JS secret scanning with passing focused tests (`collectors.rs`).
- [x] Implement P2 Tier 2 IP reputation / Evidence of Compromise indicator normalizer (`normalize_ip_reputation_and_eoc_json`) and async HTTP polling transport (`poll_ip_reputation_eoc_endpoint_async`) with passing focused and loopback E2E tests (`collectors.rs` + `easm_live_poller.rs` + `easm_live_e2e.rs`).
- [ ] Record live external P1/P2 feed polling receipts in a deployed cluster environment.
