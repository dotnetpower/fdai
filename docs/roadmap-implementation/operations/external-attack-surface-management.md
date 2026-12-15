# External Attack Surface Management (EASM) Integration implementation ledger

This delivery ledger preserves reviewable implementation scope, append-only transitions,
and resumable work while the roadmap owner remains focused on normative design.

## Implementation status

### Implementation scope

| Area | State | Evidence | Notes |
|---|---|---|---|
| Inside-Out multi-subscription ARG discovery and change deltas | implemented | `services_rs/core-control-plane/src/azure_inventory_observer/mod.rs`; `services_rs/core-control-plane/src/azure_inventory_observer/delta_changes.rs` | Existing read-only Azure Resource Graph inventory and real-time `resourcechanges` delta alerting baseline; Outside-In reconciliation is not yet wired. |
| Live CISA KEV and MSRC SUG v2.0 feed synchronization | implemented | `console_rs/src/repos/governance/live_cve_feed.rs`; `console_rs/src/repos/operations/vulnerability_risk.rs` | Existing 3-tier vulnerability/exposure classifier and SSRF-guarded advisory feed baseline. |
| Tier 1 Pure-Rust passive OSINT and ownership-verified active probes | not-started | Design accepted in `docs/roadmap/operations/external-attack-surface-management.md` | CT log, RDAP/WHOIS, BGP/ASN, passive DNS, authorization scope gate, and rate-limited TLS/HTTP probe worker remain to be built. |
| Tier 2 BYOK external EASM connectors (Defender EASM, Censys, Shodan, Criminal IP) | not-started | Design accepted in `docs/roadmap/operations/external-attack-surface-management.md` | Read-only provider adapters normalizing external census data into canonical ontology `Finding` records remain to be built. |
| Inside-Out x Outside-In reconciliation and Shadow IT classification | not-started | Design accepted in `docs/roadmap/operations/external-attack-surface-management.md` | Reconciliation states (`managed_confirmed`, `managed_drift`, `unmanaged_shadow_it`, `external_third_party`) and Console integration in `operations/vulnerability-risk` remain to be built. |

### Implementation history

| Date | State | Change | Evidence | Remaining |
|---|---|---|---|---|
| 2026-12-15 | not-started | Created normative EASM hybrid architecture owner document and implementation ledger; recorded existing Inside-Out foundation paths without reconstructing earlier commit provenance. | `current change`: `docs/roadmap/operations/external-attack-surface-management.md`, `docs/roadmap/operations/external-attack-surface-management-ko.md`, `docs/roadmap-implementation/operations/external-attack-surface-management.md`; doc-link and translation parity checks. | Implement Authorization Scope Gate, Tier 1 passive/active discovery, Tier 2 BYOK connectors, and Azure ARG reconciliation. |

### Remaining work

- [ ] Define canonical ontology schemas and the fail-closed Authorization Scope Gate for EASM seeds and active probes, backed by focused Pure-Rust unit tests.
- [ ] Implement Tier 1 passive OSINT (CT logs, RDAP/WHOIS, DNS, dangling CNAME) and ownership-verified read-only TLS/HTTP probes in shadow mode with passing focused tests.
- [ ] Implement Inside-Out x Outside-In reconciliation against Azure ARG Public IP, DNS Zone, App Gateway, Front Door, and App Service inventory with Shadow IT tagging in `operations/vulnerability-risk`.
- [ ] Add optional Tier 2 BYOK read-only provider adapters (Defender EASM, Censys, Shodan, Criminal IP) behind deployment secret configuration with contract tests.
