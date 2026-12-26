---
title: Sandboxed Visual Probing, Login/VPN Capture, and EASM Report Automation
---

# Sandboxed Visual Probing, Login/VPN Capture, and EASM Report Automation

This document defines how FDAI automates the end-to-end security analyst workflow - ingesting EASM
inventory exports or live feeds, prioritizing login, VPN, default, and exposed assets against
AI-automated attack vectors, capturing rendered screenshots inside an isolated zero-credential
sandbox, and producing reproducible HTML, Typst vector PDF, and Excel reports.

> **Scope:** Visual probing performs unauthenticated, read-only HTTP/TLS inspection and browser
> rendering against explicitly authorized scopes only. It never submits credentials, attempts
> password spraying, bypasses WAF/bot controls, or scans unauthorized third-party organizations.

> **Status:** Ephemeral RAM-only CSV/XLSX/JSON attachment parsing (`chat_attachment_analyzer.rs`),
> browser-evidence sensitive-key scrubbing (`SENSITIVE_BROWSER_KEYS`), Kata zero-credential scanner
> isolation patterns (`code_security_kata_sandbox.rs`), Typst virtual-asset vector PDF rendering
> (`pdf_engine.rs`), and XLSX export are implemented. The EASM CSV schema adapter, selective
> headless Chromium capture worker, perceptual-hash clustering, and unified HTML/PDF EASM report
> generator remain planned. See the
> [implementation ledger](../../roadmap-implementation/operations/easm-visual-probe-and-reporting.md).

## Design at a glance

Security practitioners increasingly feed EASM CSV inventories and HTML templates into general-purpose
LLM agents with browser tools to inspect login, VPN, and default pages and build executive reports.
While fast for one-off reviews, prompt-only pipelines suffer from context truncation, hallucinated
URLs or CVEs, inconsistent layouts, and unsafe browser egress. FDAI replaces ad-hoc prompting with a
three-stage deterministic-first pipeline where T0 (deterministic rules) and T1 (lightweight similarity
reuse) control ingestion, classification, capture, and rendering, and T2 (grounded LLM reasoning)
contributes clearly labeled visual hypotheses only.

![Design at a glance. The main stages are Authorized EASM CSV / API Feed, Stage 1 (T0/T1): Pure-Rust Parser + Scope Gate + HTTP/TLS/DOM/Favicon Triage, Stage 2 (Isolated Sandbox): Selective Headless Chromium Capture + pHash Deduplication, Stage 3 (T2 Optional + Render): Visual Pre-Check Signals + HTML / Typst PDF / XLSX Reports, Closed Loop: Governed Block Action -> Re-Capture Effect Verification.](../../diagrams/generated/fdai-roadmap-operations-easm-visual-probe-and-reporting-01.en.svg)

Example: an operator uploads an authorized EASM inventory CSV for `example.com`. Stage 1 parses
12,000 rows in memory, verifies scope ownership, reconciles against Azure ARG, and selects 48
high-priority login, VPN, default, and staging endpoints. Stage 2 captures 48 rendered views inside
a zero-credential sandbox, clusters them into 14 unique templates via perceptual hashing, and Stage 3
compiles a self-contained HTML report and Typst vector PDF with embedded screenshots and SHA-256
evidence hashes.

## Three-stage visual probing and report pipeline

### Stage 1: Deterministic ingestion, scope gate, and lightweight triage (T0/T1 Pure-Rust)

- **Schema ingestion:** Extend FDAI's in-memory parser
  (`console_rs/src/domains/chat/chat_attachment_analyzer.rs`, supporting up to 160 MiB / 250,000
  rows) with an `EasmInventoryCsv` profile (or direct Tier 2 API ingestion) normalizing host, IP,
  port, protocol, HTTP status, title, banner, SSL certificate metadata, tech stack, and CVE fields.
- **Authorization Scope Gate (hard block):** Every candidate URL must pass ownership verification
  (enrolled Azure resource match, DNS TXT verification, or signed operator scope manifest) before
  any active network packet is sent. Unverified third-party domains are rejected and logged.
- **Deterministic target classification:** Before launching any browser, lightweight Pure-Rust
  HTTP/TLS/DOM/Favicon probes classify high-ROI targets:
  - **Login pages:** Path patterns (`/login`, `/signin`, `/sso`, `/owa`, `/admin`, `/auth`), IdP
    `302` redirects, `<input type="password">` elements, OAuth/SAML/OIDC metadata.
  - **VPN and remote gateways:** Vendor paths, cookies, headers, certificate subjects, and Favicon
    MurmurHash fingerprints (FortiGate, GlobalProtect, Ivanti, Citrix, Cisco AnyConnect, RD Web).
  - **Default and abandoned pages:** Exact title/body fingerprints (IIS, Nginx, Apache, Tomcat,
    Spring Boot Whitelabel, `Index of /`, Swagger/Actuator/phpinfo).
  - **High-ROI peripheral and KEV targets:** `dev`/`stg`/`test`/`qa`/`old` hosts, expiring or weak
    SSL, and live `CISA KEV` / `MSRC SUG v2.0` matches via
    `console_rs/src/repos/governance/live_cve_feed.rs`.

### Stage 2: Selective headless Chromium capture in a zero-credential sandbox

Only Stage 1 high-priority targets (login, VPN, admin, default, or newly changed endpoints) enter
Stage 2 to keep resource cost, scan footprint, and attack surface minimal:

- **Rendered visual capture:** Captures post-JavaScript/SPA viewport PNGs, redirect chains, final
  URL, DOM form attributes (standalone ID/password vs SSO buttons, CAPTCHA presence, self-signup or
  password-reset links), security headers (`HSTS`, `CSP`, `X-Frame-Options`, cookie flags), and
  WAF/CDN response indicators.
- **Perceptual-hash (pHash) clustering:** Groups visually identical login, block, or error pages so
  reports highlight unique entry points instead of repeating dozens of identical screenshots.
- **Sandbox isolation invariants:** Modeled on the Kata scanner isolation pattern in the removed
  [`code_security_kata_sandbox.rs`](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/services_rs/core-control-plane/src/migrated/fdai/delivery/code_security_kata_sandbox.rs):
  - **Zero credentials:** No Azure Managed Identity, no cloud tokens, no database DSNs, no secrets.
  - **Strict egress firewall:** Hard-blocks cloud IMDS (`169.254.169.254`), loopback (`127.0.0.0/8`,
    `::1`), link-local (`169.254.0.0/16`), RFC1918 private networks (`10.0.0.0/8`, `172.16.0.0/12`,
    `192.168.0.0/16`), and non-HTTP(S) schemes (`file://`, `chrome://`, `javascript:`).
  - **Bounded execution:** Per-domain rate limits (1-2 requests/sec), hard navigation timeout
    (10-15s), memory/CPU caps, and ephemeral container teardown after each batch to contain
    Chromium renderer vulnerabilities.

### Stage 3: Evidence separation, sensitive-data governance, and multi-format reports

- **Deterministic facts vs. T2 visual hypotheses:**
  - T0/T1 facts (HTTP status, TLS expiry, missing HSTS, `<input type="password">`, KEV match) are
    recorded as deterministic evidence.
  - Optional T2 vision/LLM review may annotate visual cues (exposed version footers, legacy admin UI
    styling, visible internal system names or test notices) strictly labeled as `pre-check signal`
    (`T2 hypothesis`, requiring operator verification) and never as confirmed CVEs.
- **Sensitive artifact governance:** Extends FDAI's `SENSITIVE_BROWSER_KEYS` scrubbing contract in
  `console_rs/src/domains/evidence/part1_panel_ids.rs`. Raw DOM/cookies/session tokens are stripped
  immediately; screenshots are stored encrypted with RBAC gating, explicit retention TTL, and
  optional redaction before export.
- **Multi-format report generation (zero LLM layout hallucination):**
  - **Self-contained HTML report:** Pure-Rust rendered report with interactive category filters
    (Login, VPN, Default, KEV, Shadow IT), embedded screenshots, deterministic counts, and SHA-256
    evidence digests.
  - **Typst vector PDF report:** Reuses `compile_typst_to_pdf` (`console_rs/src/pdf_engine.rs`) with
    in-memory `VirtualAsset` image embedding and full-text wrapping (no ellipsis truncation).
  - **Excel workbook (XLSX):** Reuses `fdai-xlsx-export`
    (`console_rs/src/domains/evidence/part3_evidence_reports_export_xlsx.rs`) with formula
    neutralization for tabular remediation tracking.

## Honest analytical boundaries: what read-only capture can and cannot prove

| Assessment question | Read-only capture capability | Required verification / boundary |
|---|---|---|
| Is a login, VPN, or default page publicly reachable? | **Confirmed (T0/T1)** via rendered DOM, HTTP status, and screenshot | Rate-limited unauthenticated `GET` only |
| Are TLS expiry, weak protocols, or missing security headers present? | **Confirmed (T0)** via direct handshake and response headers | Deterministic observation |
| Is MFA enforced on a discovered login form? | **Cannot confirm from screen 1 alone** (MFA often appears in step 2) | Mark as `pre-check signal`; verify against internal Entra Conditional Access policies |
| Is a WAF/Bot-blocked or mTLS portal vulnerable? | **Cannot inspect behind 403/challenge**; never attempt bypass | Classify explicitly as `access_controlled_by_waf_or_mtls` |
| Is a banner-reported software version exploitable? | **Suspicion only** due to OS security backports | Label as `pre-check signal`; confirm via cloud/package inventory |
| Are post-authentication workflows or credentials weak? | **Out of scope (prohibited)** | Never submit credentials, spray passwords, or send exploit payloads |

## From static snapshots to continuous closed-loop verification

Ad-hoc analyst HTML reports represent a static point-in-time snapshot. Integrating visual probing
into FDAI turns that snapshot into a continuous control loop:

1. **Visual and surface diffing:** Alert automatically when a new login/VPN/default endpoint appears
   or a monitored portal's pHash changes unexpectedly.
2. **Inside-Out correlation:** Pair external portal screenshots with Entra sign-in spray signals and
   Azure resource ownership on a single Console panel.
3. **Post-remediation re-capture (effect verification):** After an operator approves blocking an
   abandoned default server or staging portal (`remediate.disable-public-access` or
   `ops.upsert-network-rule`), FDAI re-probes the URL to verify external inaccessibility and attaches
   the before/after proof to the immutable audit record.

## Related docs

| To learn about | Read |
|---|---|
| Two-tier EASM hybrid architecture and scope gate | [external-attack-surface-management.md](external-attack-surface-management.md) |
| Complete 12-domain EASM detection taxonomy | [easm-detection-taxonomy.md](easm-detection-taxonomy.md) |
| AI-automated offensive threats, attacker ROI, and defense priorities | [ai-offensive-exposure-defense.md](ai-offensive-exposure-defense.md) |
| Implementation status and remaining work | [easm-visual-probe-and-reporting.md (ledger)](../../roadmap-implementation/operations/easm-visual-probe-and-reporting.md) |
| Isolated Kata scanner sandbox reference model | [code-security-scanning.md](code-security-scanning.md) |
| Data governance, privacy classification, and retention controls | [data-governance.md](../architecture/data-governance.md) |
