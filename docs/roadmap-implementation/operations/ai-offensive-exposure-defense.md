# AI-Automated Offensive Threats, Attacker ROI, and Exposure Defense implementation ledger

This delivery ledger preserves reviewable implementation scope, append-only transitions,
and resumable work while the roadmap owner remains focused on normative design.

## Implementation status

### Implementation scope

| Area | State | Evidence | Notes |
|---|---|---|---|
| Per-IP password spray, MFA fatigue, post-denial breakout, and impossible travel detection | implemented | `crates/core/fdai-domain-core/src/subscription_security_shield/entra_signin_detector.rs`; `services_rs/core-control-plane/src/subscription_shield_collector/agentic_multi_surface/mod.rs` | Pure-Rust T0 analyzer with corporate NAT proxy dampening and `verifiedThreatActorIP` checks. |
| Entra auth bypass (`AP-17`) and App/SP credential hijack (`AP-18`) signatures | implemented | `config/subscription-security-attack-paths.json` | Currently routes findings to `tool.file-security-followup`; governed Entra containment `ActionType`s are not yet registered. |
| Distributed and IP-rotated password spray detection | not-started | Design accepted in `docs/roadmap/operations/ai-offensive-exposure-defense.md` | Tenant-wide/app-scoped `50126`/`50053` velocity baselines and ASN/User-Agent clustering remain to be added to `entra_signin_detector.rs`. |
| Sub-5-minute public-exposure-to-containment loop | not-started | Design accepted in `docs/roadmap/operations/ai-offensive-exposure-defense.md` | Wiring risky `resourcechanges` port/public-access deltas to governed containment proposals in shadow mode remains to be built. |
| Governed Entra identity containment `ActionType`s | not-started | Design accepted in `docs/roadmap/operations/ai-offensive-exposure-defense.md` | `remediate.revoke-entra-sessions`, `remediate.remove-rogue-app-credential`, and `remediate.block-ca-named-location` behind the seven safeguards remain to be registered and tested. |

### Implementation history

| Date | State | Change | Evidence | Remaining |
|---|---|---|---|---|
| 2026-12-15 | not-started | Created AI-automated offensive threats and ROI defense owner document and implementation ledger; documented existing Entra sign-in and attack-path baselines plus four hardening upgrades. | `current change`: `docs/roadmap/operations/ai-offensive-exposure-defense.md`, `docs/roadmap/operations/ai-offensive-exposure-defense-ko.md`, `docs/roadmap-implementation/operations/ai-offensive-exposure-defense.md`; doc-link and translation parity checks. | Implement distributed spray detection, sub-5m exposure containment proposals, governed Entra containment actions, and external portal correlation. |

### Remaining work

- [ ] Add distributed IP-rotated password spray velocity and ASN/User-Agent clustering detectors to `entra_signin_detector.rs` with synthetic low-and-slow spray regression tests.
- [ ] Connect high-risk `resourcechanges` public-port and public-access deltas to shadow-mode T0 containment proposals backed by existing network/public-access `ActionType`s and post-action verification.
- [ ] Register and test `remediate.revoke-entra-sessions`, `remediate.remove-rogue-app-credential`, and `remediate.block-ca-named-location` with distinct human approval and executor identities, dry-run, rollback, and two-phase audit.
- [ ] Correlate Outside-In discovered login and VPN portals with Entra Conditional Access enforcement and sign-in spray signals.
