---
title: AI-Automated Offensive Threats, Attacker ROI, and Exposure Defense
---

# AI-Automated Offensive Threats, Attacker ROI, and Exposure Defense

This document analyzes how modern threat actors combine continuous internet-wide port monitoring,
agentic offensive AI frameworks, and return-on-investment (ROI) economics - centered on login
attacks and password spraying - to compromise enterprise infrastructure in minutes. It maps those
tactics against FDAI's existing detectors and defines four high-ROI defensive upgrades.

> **Scope:** This document models defensive detection, containment, and verification controls for
> FDAI. It contains no exploit payloads, offensive tooling instructions, or customer-specific
> incident data.

> **Status:** Per-IP password spray detection with NAT proxy dampening, MFA fatigue detection,
> post-denial breakout detection, real-time Azure `resourcechanges` delta alerting, and Entra
> App/Service Principal hijack attack-path signatures (`AP-17`, `AP-18`) are implemented. Distributed
> IP-rotated spray detection, sub-5-minute exposure containment loops, and governed Entra identity
> containment `ActionType`s remain planned. See the
> [implementation ledger](../../roadmap-implementation/operations/ai-offensive-exposure-defense.md).

## Design at a glance

Attackers no longer rely on manual reconnaissance. Automated scanners index newly opened ports
within 5 to 60 minutes, and agentic offensive frameworks chain reconnaissance, high-ROI target
selection, credential attacks, and cloud persistence at machine speed. Defending against automated
ROI-driven attacks requires matching their timeline with deterministic-first (T0, deterministic
rules; T1, lightweight similarity reuse) detection and approval-governed containment rather than
periodic manual audits.

Example: an operator opens TCP `3389` on a test VM or exposes a staging login portal without MFA.
Instead of waiting for a weekly report, FDAI detects the Azure `resourcechanges` delta in near real
time, correlates incoming distributed `50126` sign-in failures against that entry point, and raises
an approval-ready containment plan within minutes.

## Real-time attacker reconnaissance and exposure-to-compromise timelines

Threat actors, initial access brokers (IABs), and automated botnets continuously scan the public
internet or consume commercial scan indices. Published threat-intelligence observations (including
Unit 42, GreyNoise, and Microsoft Digital Defense reporting) establish a narrow defense window:

| Exposure lifecycle milestone | Observed industry timeline | Defensive implication for FDAI |
|---|---|---|
| **First probe on newly opened port** | 5 to 60 minutes after public IP / NSG exposure | Periodic daily or weekly scans miss initial compromise; real-time change deltas are mandatory |
| **Automated vulnerability / login probing** | Minutes to a few hours after discovery | Exposed VPNs, dev portals, and RDP/SSH endpoints attract immediate credential and N-day probes |
| **Honeypot / unhardened asset compromise** | Majority compromised within 24 hours | Containment must operate on a sub-5-minute to sub-hour loop with pre-validated rollback |

## Agentic offensive AI frameworks (ARTEX-class threat model)

In 2026, public advisories (including Microsoft Security and FBI IC3 reporting on ARTEX, an
open-source Go and multi-LLM agentic offensive framework abused by threat groups such as
Storm-0940 and Storm-3358) demonstrated how AI collapses attacker operational cost:

- **Autonomous attack-surface discovery:** Multi-agent loops ingest seed domains, query public
  metadata, classify web portals (login pages, SSL VPN gateways, default pages, legacy apps), and
  prioritize entry points without human analysts.
- **Parallel credential and vulnerability campaigns:** Once high-ROI entry points are ranked,
  automated workers execute low-and-slow or IP-rotated password spraying, test known edge-device
  CVEs (CISA KEV), and pivot immediately on the first valid credential.
- **Cloud identity persistence:** After initial access, attackers frequently target Microsoft Entra
  ID applications and Service Principals - injecting rogue secrets or certificates (`AP-18`) to
  survive user password resets and maintain stealthy Graph API access.

## Attacker ROI economics: why login attacks and password spraying dominate

Threat actors allocate effort by cost per successful breach. Writing or purchasing a zero-day
exploit is expensive and fragile; exploiting exposed login surfaces and weak identity hygiene yields
vastly higher ROI:

| Attack vector | Attacker cost | Detection evasion & scale | Why attackers prioritize it |
|---|---|---|---|
| **Password spraying (low-and-slow / IP-rotated)** | Very low (automated across proxy/residential botnets) | Evades per-account lockout thresholds and per-IP rate limits | Microsoft telemetry reports 7,000+ password attacks/sec, ~97% password spray; 99.9%+ compromised accounts lacked strong MFA |
| **Credential stuffing & stealer logs** | Low (reused passwords from third-party breaches) | Blends into normal login traffic | Immediately bypasses perimeter firewalls via legitimate authentication flows |
| **MFA fatigue (prompt bombing)** | Low | Exploits human approval exhaustion (`500121` denials) | Converts valid passwords into full sessions when number-matching or FIDO2 is absent |
| **Peripheral / Shadow IT portals** | Low (automated EASM-style discovery) | Often omitted from enterprise Conditional Access and WAF rules | Dev/staging/legacy VPN portals frequently allow single-factor auth or run unpatched edge code |
| **Zero-day exploit development** | Very high | High operational burn risk | Reserved for high-value targets when identity and N-day paths fail |

## Current FDAI defensive baseline

FDAI already implements strong Inside-Out detection primitives that directly counter several stages
of this kill chain:

- **Entra ID sign-in behavioral detector (`crates/core/fdai-domain-core/src/subscription_security_shield/entra_signin_detector.rs`):**
  Pure-Rust T0 analyzer over `SigninLogs` and `AADServicePrincipalSignInLogs` detecting:
  - Per-IP fanout password spraying (`>= 5` distinct failed accounts per IP) with corporate NAT proxy
    dampening to suppress false positives.
  - Per-user brute-force bursts (`>= 15` credential failures), MFA fatigue (`500121` >= 3 in 30m),
    post-denial breakout (`>= 5` failures followed by success within 15m), impossible travel
    (Haversine distance and velocity), and `verifiedThreatActorIP` matches.
- **Entra attack-path catalog (`config/subscription-security-attack-paths.json`):**
  Includes `AP-17` (Entra authentication bypass and token survival) and `AP-18` (Entra Application /
  Service Principal credential and ownership hijacking), directly matching post-compromise
  persistence patterns observed in ARTEX-assisted intrusions.
- **Near-real-time exposure delta monitoring (`services_rs/core-control-plane/src/azure_inventory_observer/delta_changes.rs`):**
  Streams Azure `resourcechanges` deltas across 50+ subscriptions to alert operators immediately
  when public access, NSG rules, or network boundaries change.
- **Proven public exposure (`services_rs/core-control-plane/src/azure_inventory_observer/public_exposure.rs`):**
  A change record names a new resource without its settings, so FDAI never concludes exposure from
  it. Every full read of the resources judges the current rules, and an alert follows only when a
  resource became open since the previous read. This covers a resource that was created open, a rule
  that was added later, and a public address that was attached to an open network. The alert names the
  rule and only the ports of that rule. What cannot be judged raises no alert and is judged again with
  the next read. The first read of a subscription only notes what is already open. Services whose
  firewall rules Azure Resource Graph does not return, such as SQL servers and Azure Cache for Redis,
  are not called exposed here; changes of those services are still reported.
- **Live exploit intelligence (`console_rs/src/repos/governance/live_cve_feed.rs`):**
  Synchronizes `CISA KEV` and `MSRC SUG v2.0` feeds with strict HTTPS allowlist and SSRF guards.

## Four high-ROI defensive hardening upgrades

Closing the remaining gap against ARTEX-class automated attackers requires four targeted upgrades,
all aligned with FDAI's deterministic-first architecture and seven execution safeguards:

### 1. Distributed and IP-rotated password spray detection

- **Gap:** Current detection emphasizes per-IP fanout (`>= 5` distinct accounts per single source
  IP). Botnet and residential-proxy sprays rotate IPs per attempt, staying below per-IP thresholds.
- **Upgrade:** Add tenant-wide and application-scoped `50126`/`50053` failure-velocity baselines,
  ASN/user-agent/device-fingerprint clustering, and cross-IP low-and-slow correlation windows inside
  `entra_signin_detector.rs`.

### 2. Sub-5-minute exposure-to-containment loop

- **Gap:** Real-time `resourcechanges` deltas raise alerts, but newly opened high-risk ports (`22`,
  `3389`, `1433`, `5432`, `6379`, `9200`) and unintended public-access toggles still rely on manual
  triage before containment.
- **Upgrade:** Route proven public exposure directly into T0 containment
  proposals using existing governed actions (`remediate.disable-public-access`,
  `remediate.restrict-network-access`, `ops.upsert-network-rule`), starting in shadow mode (observation
  mode) and supporting explicit standing authorization or fast human approval (human-in-the-loop,
  HIL) with automated post-change verification.

### 3. Governed Entra identity containment `ActionType`s

- **Gap:** `AP-17` and `AP-18` currently terminate in `tool.file-security-followup` tickets rather
  than governed containment actions.
- **Upgrade:** Register three auditable, rollback-aware Entra containment `ActionType`s behind
  FDAI's risk gate and seven safeguards (distinct approval and executor identities, logical target
  lock, idempotency key, dry-run, stop condition, rollback, and two-phase audit):
  - `remediate.revoke-entra-sessions`: Revoke active refresh tokens on confirmed post-denial
    breakout or high-risk compromise.
  - `remediate.remove-rogue-app-credential`: Remove unauthorized newly injected App/Service
    Principal key credentials (`AP-18`).
  - `remediate.block-ca-named-location`: Add verified malicious spray IP/CIDR clusters to a bounded
    Conditional Access named-location block list with automatic TTL expiry.

### 4. Peripheral and Shadow IT portal correlation

- **Gap:** Standalone external login and VPN portals outside Azure ARG or Entra Conditional Access
  escape internal sign-in visibility.
- **Upgrade:** Link Outside-In login/VPN discoveries from
  [external-attack-surface-management.md](external-attack-surface-management.md) and
  [easm-visual-probe-and-reporting.md](easm-visual-probe-and-reporting.md) directly to Entra
  Conditional Access coverage checks and sign-in spray detectors so every discovered external portal
  is audited for SSO/MFA enforcement.

## Related docs

| To learn about | Read |
|---|---|
| Two-tier EASM hybrid architecture and reconciliation | [external-attack-surface-management.md](external-attack-surface-management.md) |
| Complete 12-domain EASM detection taxonomy | [easm-detection-taxonomy.md](easm-detection-taxonomy.md) |
| Sandboxed visual probing, login/VPN capture, and report automation | [easm-visual-probe-and-reporting.md](easm-visual-probe-and-reporting.md) |
| Implementation status and remaining work | [ai-offensive-exposure-defense.md (ledger)](../../roadmap-implementation/operations/ai-offensive-exposure-defense.md) |
| Observability, event correlation, and deterministic-first detection | [observability-and-detection.md](../rules-and-detection/observability-and-detection.md) |
| Security boundaries and identity separation | [security-and-identity.md](../architecture/security-and-identity.md) |
