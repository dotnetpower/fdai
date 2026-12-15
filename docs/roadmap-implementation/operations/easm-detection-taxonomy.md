# EASM Detection Taxonomy and FDAI Coverage Matrix implementation ledger

This delivery ledger preserves reviewable implementation scope, append-only transitions,
and resumable work while the roadmap owner remains focused on normative design.

## Implementation status

### Implementation scope

| Area | State | Evidence | Notes |
|---|---|---|---|
| Domain 10 cloud misconfigurations and 30 subscription attack paths | implemented | `config/subscription-security-attack-paths.json`; `console_rs/src/repos/operations/vulnerability_risk.rs` | Inside-Out Azure ARG coverage (`AP-01`..`AP-30`, `DET-001`..`DET-148`) is active; external view correlation remains open. |
| Domain 5 live CISA KEV and MSRC advisory matching | implemented | `console_rs/src/repos/governance/live_cve_feed.rs` | Live feed sync exists; external banner pre-check matching without OS-backport false promotion remains open. |
| P0 Outside-In detectors (Domains 1, 2, 3, 4, 5 external) | not-started | Design accepted in `docs/roadmap/operations/easm-detection-taxonomy.md` | Shadow IT, login/VPN/admin portals, external DB/storage ports, DevOps/default pages, and external KEV correlation remain to be implemented. |
| P1 Outside-In detectors (Domains 6, 7, 8, 9 external) | not-started | Design accepted in `docs/roadmap/operations/easm-detection-taxonomy.md` | HTTP security headers/GDPR cookies, active external TLS posture, DNS/EPP/dangling CNAME/SPF/DMARC, and web/JS secret leakage remain to be implemented. |
| P2 Outside-In detectors (Domains 11, 12 external) | not-started | Design accepted in `docs/roadmap/operations/easm-detection-taxonomy.md` | IoT/OT/ICS exposure and external IP reputation / Evidence of Compromise ingestion via Tier 2 connectors remain to be implemented. |

### Implementation history

| Date | State | Change | Evidence | Remaining |
|---|---|---|---|---|
| 2026-12-15 | not-started | Created 12-domain EASM detection taxonomy owner document and implementation ledger; mapped existing Inside-Out capabilities against Outside-In P0/P1/P2 rollout priorities. | `current change`: `docs/roadmap/operations/easm-detection-taxonomy.md`, `docs/roadmap/operations/easm-detection-taxonomy-ko.md`, `docs/roadmap-implementation/operations/easm-detection-taxonomy.md`; doc-link and translation parity checks. | Implement P0, P1, and P2 Outside-In deterministic rules and ontology mappings. |

### Remaining work

- [ ] Register canonical rule IDs and 3-tier classification mappings (`confirmed` CVE/KEV vs `latent` exposure risk vs `predictive` pre-check signal) for all P0 Outside-In domains (1-5) with deterministic fixture tests.
- [ ] Implement P1 external hygiene detectors for HTTP headers, TLS handshake posture, DNS/dangling CNAME, email auth (SPF/DMARC/DKIM), and public JS secret scanning with passing focused tests.
- [ ] Implement P2 Tier 2 connector normalizers for IoT/OT/ICS device exposures and external IP reputation / Evidence of Compromise indicators.
