---
title: External Attack Surface Management (EASM) Integration
---

# External Attack Surface Management (EASM) Integration

This document defines how FDAI combines its existing Inside-Out cloud control plane with an
Outside-In external attack surface management (EASM) capability. It establishes the architectural
boundary between customer-hosted discovery and global internet census platforms, defines a two-tier
hybrid discovery model, and integrates external findings into FDAI's governed control loop.

> **Scope:** External discovery reads public metadata and performs bounded, authorization-gated
> read-only observation only. It never performs unauthorized third-party scanning, exploitation,
> credential testing, or full-IPv4 census sweeps. All examples use synthetic domains such as
> `example.com`.

> **Status:** Inside-Out multi-subscription discovery, live CISA KEV and MSRC feed synchronization,
> 3-tier exposure classification, and governed remediation actions are implemented. The Outside-In
> seed-based discovery engine, BYOK (Bring Your Own Key) external EASM adapters, and automated
> Inside-Out/Outside-In reconciliation remain planned. See the
> [implementation ledger](../../roadmap-implementation/operations/external-attack-surface-management.md).

> **Authority:** External discovery emits non-authoritative `Finding` records under Heimdall's
> observation boundary. Findings never grant mutation authority; every containment or remediation
> action still passes through Forseti, Tyr, human approval (human-in-the-loop, HIL), and the
> isolated Executor with independent effect verification.

## Design at a glance

FDAI already observes cloud environments from the inside out across 50+ Azure subscriptions in near
real time using Azure Resource Graph (ARG) and change deltas. External EASM adds the attacker's
outside-in view from seed domains, IP blocks, certificates, and optional third-party census APIs,
then reconciles both views to isolate unmanaged Shadow IT and connect exposure directly to
governed remediation.

![Design at a glance. The main stages are Authorized Seeds (Domains, IP Blocks, ASNs), Tier 1: Built-in Pure-Rust Passive OSINT + Read-Only Probes, Tier 2: Optional BYOK EASM APIs (Defender EASM, Censys, Shodan, Criminal IP), Inside-Out x Outside-In Reconciliation Engine, Azure ARG Multi-Subscription Inventory (Inside-Out), 3-Tier Classifier (Confirmed CVE/KEV vs Exposure Risk vs Pre-Check Signal), FDAI Control Loop (T0/T1/T2 -> Safety Check -> Human Approval -> Executor -> Re-Verify).](../../diagrams/generated/fdai-roadmap-operations-external-attack-surface-management-01.en.svg)

Example: an operator registers `example.com` as an authorized seed domain. Passive Certificate
Transparency (CT) logs reveal `legacy-vpn.example.com` on a public IP missing from Azure ARG
subscriptions. FDAI classifies it as unmanaged Shadow IT, correlates its banner against CISA KEV,
raises a prioritized finding in the Console, and routes approved network restriction through the
isolated Executor.

## Inside-Out vs. Outside-In capability boundary

Comparing FDAI's current Inside-Out control plane against dedicated Outside-In EASM platforms
(such as Microsoft Defender EASM, Censys ASM, Palo Alto Cortex Xpanse, and Criminal IP ASM) shows
where each model excels and why combining them closes operational blind spots.

| Capability area | Dedicated EASM (Outside-In) | FDAI today (Inside-Out) | Combined FDAI target |
|---|---|---|---|
| **Discovery trigger** | Seed domains, IP blocks, ASNs, WHOIS, CT logs, global crawl | Multi-subscription Azure ARG and `resourcechanges` deltas | Seed-based Outside-In reconciled continuously against Azure ARG |
| **Shadow IT visibility** | Strong for forgotten domains, subsidiaries, unmanaged cloud | Limited to enrolled subscriptions and registered repositories | Exact diff between public footprint and enrolled cloud inventory |
| **Internal context** | Cannot see IAM roles, RBAC, private subnets, or Entra CA policies | Full RBAC, NSG, Private Link, Entra sign-in, and code-to-cloud graph | External entry points linked to internal blast radius (impact scope) |
| **Vulnerability evidence** | Banner-based CVE/KEV inference (risk of OS backport false positives) | Live CISA KEV + MSRC SUG v2.0 + code/package/cloud confirmation | Separate banner pre-check signals from confirmed cloud/package CVEs |
| **Remediation loop** | Alerts, dashboards, CSV export, manual tickets | Governed `ActionType` catalog with 7 safeguards and effect verification | End-to-end exposure detection, approval-gated blocking, and re-probe |

## Why full IPv4 census scanning does not belong inside customer-hosted FDAI

A common misconception is that scanning the entire public IPv4 address space
(`1.0.0.0-255.255.255.255`, ~3.7 billion routable addresses) is a standard feature of general
security products. In practice, full internet census scanning is operated by only a handful of
centralized SaaS intelligence vendors (such as Censys, Shodan, Microsoft Defender EASM, Cortex
Xpanse, and Criminal IP) that maintain dedicated global scanner fleets, abuse-handling teams, and
massive historical data lakes.

Embedding a full-IPv4 scanner inside a customer-hosted FDAI deployment is not supported for four
concrete reasons:

- **Cloud acceptable-use and legal risk:** Scanning unowned third-party IP ranges from Azure VMs or
  Container Apps violates the Azure Penetration Testing Rules of Engagement, triggers abuse
  takedowns, and creates legal exposure under computer-misuse laws.
- **Constitutional boundary:** The [FDAI Constitution](../architecture/fdai-constitution.md)
  restricts FDAI to customer-owned or explicitly authorized scopes under read-only observation and
  governed actions. Unbounded internet-wide probing falls outside that boundary.
- **Infrastructure cost and noise:** Continuous multi-port global sweeps across 3.7 billion IPs
  require dedicated high-throughput scanning clusters, petabyte-scale storage, and abuse-desk
  operations that would dwarf the customer's control-plane budget.
- **Operational redundancy:** Enterprise teams need fast visibility into *their own* assets and
  changes, which seed-driven discovery plus optional census APIs deliver at a fraction of the cost.

## Two-tier hybrid discovery architecture

FDAI resolves the Outside-In gap through a two-tier Pure-Rust architecture that preserves zero-secret
hygiene, customer-agnostic packaging, and cloud-provider-neutral (CSP-neutral) contracts.

### Tier 1: Built-in Pure-Rust seed-based discovery (default, no external license required)

Tier 1 runs inside FDAI's read-only observation plane using only authorized organizational seeds
(root domains, verified IP CIDRs, and ASNs):

1. **Passive OSINT enumeration (zero packets sent to targets):**
   - Certificate Transparency (CT) log queries for subdomain and SAN discovery.
   - RDAP/WHOIS registration metadata, expiry windows, and EPP lock status codes.
   - BGP/ASN prefix lookup and passive DNS resolution (`A`, `AAAA`, `CNAME`, `MX`, `TXT`, `NS`).
   - Dangling DNS / subdomain takeover fingerprint checks on unresolved CNAME targets.
2. **Ownership-verified, read-only active probes:**
   - Executed only after the target passes the Authorization Scope Gate (matched to enrolled Azure
     Public IP / DNS Zone, verified via DNS TXT proof, or recorded in an operator-approved scope
     manifest).
   - Bounded TLS handshake inspection (expiry, chain, SAN, protocol version, cipher suite) and
     read-only HTTP `HEAD`/`GET` metadata collection (status, redirects, security headers, server
     banners, favicon hash) with strict per-host rate limits.

### Tier 2: Optional BYOK external EASM connectors (global census lake consumption)

Organizations that require historical global IPv4 census data, dark-web/OSINT correlation, or
pre-computed multi-subsidiary graphs connect their existing EASM subscriptions through read-only
provider adapters configured via deployment secrets:

- **Microsoft Defender EASM** (Azure REST API / Log Analytics / CSV export ingestion)
- **Censys ASM / Search API** (global host, certificate, and risk-type feeds)
- **Shodan API** (exposed port, banner, and ICS/IoT metadata)
- **Criminal IP ASM / Asset API** (domain, IP reputation, and OSINT exposure feeds)

All connectors normalize into the same canonical FDAI ontology records so downstream classification,
attack-path analysis, and Console presentation remain vendor-neutral.

## Reconciliation, terminology, and Console integration

### Inside-Out x Outside-In reconciliation

Every discovered external host, IP, certificate, and endpoint is matched against FDAI's canonical
Azure inventory (`Public IP`, `Application Gateway`, `Azure Front Door`, `App Service`,
`Container Apps`, `DNS Zone`, `Entra App Proxy`) and classified into one of four ownership states:

| Ownership state | Definition | Operational consequence |
|---|---|---|
| `managed_confirmed` | External asset matches an enrolled cloud resource and owner | Full context: combine external exposure with internal RBAC, NSG, and sign-in logs |
| `managed_drift` | Enrolled cloud resource exposes an unexpected port, TLS policy, or endpoint | Immediate drift finding linked to governed network/TLS remediation actions |
| `unmanaged_shadow_it` | Public asset resolves to an authorized seed domain or IP block but is absent from cloud inventory | High-priority Shadow IT finding routed for owner attribution and containment review |
| `external_third_party` | Seed-linked CNAME or SaaS endpoint hosted on third-party infrastructure | Monitored for dangling CNAME takeover, TLS expiry, and supply-chain risk only |

### Three-tier risk classification and terminology

To avoid false-positive fatigue and maintain audit accuracy, external observations map directly into
FDAI's existing 3-tier classification model in
`console_rs/src/repos/operations/vulnerability_risk.rs`:

- **Confirmed vulnerabilities (`confirmed`):** Reserved strictly for verified CVE or CISA KEV
  matches backed by authoritative package, cloud, or exact-version evidence.
- **Exposure and attack-path risk (`latent`):** Misconfigurations, exposed admin/VPN/DB surfaces,
  expired certificates, dangling DNS records, and Shadow IT assets that increase blast radius.
- **Pre-check signals (`predictive`):** Banner-only version suspicions (where OS backports cannot be
  ruled out) and visual/contextual T2 hypotheses requiring verification.

### Console information architecture (IA)

External attack surface capabilities integrate into existing FDAI Console domains rather than adding
new top-level navigation items:

- **Operations -> Vulnerability and Exposure Risk:** Displays unified Inside-Out + Outside-In
  findings, Shadow IT tags, and KEV priority filters.
- **Evidence -> Browser Evidence & Reports:** Retains scrubbed visual probe artifacts and exports
  HTML, Typst vector PDF, and XLSX attack-surface reports.
- **Operations -> Approvals / Actions:** Governs containment actions (such as disabling public
  access or updating NSG rules) with two-phase audit and independent re-probe verification.

## Governance, safety, and phased rollout

Every external discovery capability starts in shadow mode (observation mode, where FDAI records
findings without applying changes) and enforces three non-negotiable guardrails:

1. **Authorization Scope Gate:** No active HTTP, TLS, or browser probe runs against an unverified
   host. Every authorized seed and scope exception writes an immutable audit entry.
2. **Zero-credential network isolation:** External probes run without cloud Managed Identity tokens
   and block access to IMDS (`169.254.169.254`), loopback (`127.0.0.0/8`), RFC1918 private ranges,
   and local file schemes.
3. **Deterministic-first separation:** T0 (deterministic rules) and T1 (lightweight similarity reuse)
   perform parsing, classification, KEV matching, and reconciliation. T2 (grounded LLM reasoning)
   adds contextual triage summaries only and never promotes an unverified finding to confirmed CVE
   status or triggers remediation directly.

## Related docs

| To learn about | Read |
|---|---|
| Complete 12-domain EASM detection taxonomy and priority mapping | [easm-detection-taxonomy.md](easm-detection-taxonomy.md) |
| AI-automated offensive threats, attacker ROI, and identity/exposure defense | [ai-offensive-exposure-defense.md](ai-offensive-exposure-defense.md) |
| Sandboxed visual probing, login/VPN capture, and report automation | [easm-visual-probe-and-reporting.md](easm-visual-probe-and-reporting.md) |
| Implementation status and remaining work | [external-attack-surface-management.md (ledger)](../../roadmap-implementation/operations/external-attack-surface-management.md) |
| Security boundaries, identity isolation, and safety invariants | [security-and-identity.md](../architecture/security-and-identity.md) |
| FDAI Constitution and authority boundaries | [fdai-constitution.md](../architecture/fdai-constitution.md) |
