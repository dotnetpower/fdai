# Sandboxed Visual Probing, Login/VPN Capture, and EASM Report Automation implementation ledger

This delivery ledger preserves reviewable implementation scope, append-only transitions,
and resumable work while the roadmap owner remains focused on normative design.

## Implementation status

### Implementation scope

| Area | State | Evidence | Notes |
|---|---|---|---|
| Ephemeral in-memory CSV/XLSX/JSON attachment parser | implemented | `console_rs/src/domains/chat/chat_attachment_analyzer.rs` | Supports up to 160 MiB / 250,000 rows in RAM with zero disk persistence; `EasmInventoryCsv` schema profile is not yet added. |
| Browser-evidence sensitive-key scrubbing and Kata zero-credential isolation pattern | implemented | `console_rs/src/domains/evidence/part1_panel_ids.rs`; `services_rs/core-control-plane/src/migrated/fdai/delivery/code_security_kata_sandbox.rs` | Provides `SENSITIVE_BROWSER_KEYS` scrubbing (`raw_screenshot`, `raw_dom`, `cookies`, etc.) and zero-credential sandbox isolation reference. |
| Typst vector PDF virtual-asset renderer and XLSX exporter | implemented | `console_rs/src/pdf_engine.rs`; `console_rs/src/domains/evidence/part2_evidence_reports_export_pdf.rs`; `console_rs/src/domains/evidence/part3_evidence_reports_export_xlsx.rs` | Supports in-memory `VirtualAsset` image embedding in Typst PDF and formula-neutralized XLSX export. |
| Stage 1 EASM CSV profile and Pure-Rust login/VPN/default triage | not-started | Design accepted in `docs/roadmap/operations/easm-visual-probe-and-reporting.md` | EASM CSV normalization, Authorization Scope Gate, and deterministic HTTP/TLS/DOM/Favicon classifiers remain to be built. |
| Stage 2 zero-credential Headless Chromium capture worker and pHash clustering | not-started | Design accepted in `docs/roadmap/operations/easm-visual-probe-and-reporting.md` | Isolated egress-filtered container blocking IMDS/RFC1918/loopback/`file://`, per-domain rate limits, and pHash deduplication remain to be built. |
| Stage 3 self-contained HTML / Typst PDF / XLSX EASM report generator and re-capture verification | not-started | Design accepted in `docs/roadmap/operations/easm-visual-probe-and-reporting.md` | Deterministic report templates with embedded scrubbed screenshots, T2 visual pre-check signal separation, and post-remediation re-probe verification remain to be built. |

### Implementation history

| Date | State | Change | Evidence | Remaining |
|---|---|---|---|---|
| 2026-12-15 | not-started | Created sandboxed visual probing and EASM report automation owner document and implementation ledger; recorded existing attachment, evidence-scrubbing, sandbox, and PDF/XLSX foundations. | `current change`: `docs/roadmap/operations/easm-visual-probe-and-reporting.md`, `docs/roadmap/operations/easm-visual-probe-and-reporting-ko.md`, `docs/roadmap-implementation/operations/easm-visual-probe-and-reporting.md`; doc-link and translation parity checks. | Implement Stage 1 EASM CSV triage, Stage 2 isolated Chromium capture worker, Stage 3 HTML/PDF/XLSX reports, and post-block re-capture verification. |

### Remaining work

- [ ] Add `EasmInventoryCsv` schema detection, Authorization Scope Gate validation, and Pure-Rust login/VPN/default/dev triage rules with unit tests on synthetic datasets.
- [ ] Build the zero-credential Headless Chromium capture worker with egress tests proving IMDS (`169.254.169.254`), loopback, RFC1918, and `file://` requests fail closed.
- [ ] Implement pHash visual clustering, RBAC-gated encrypted screenshot retention with TTL, and strict separation of T0/T1 facts from T2 visual pre-check signals.
- [ ] Implement self-contained HTML, Typst vector PDF (`VirtualAsset`), and XLSX EASM report exporters plus post-remediation re-capture effect verification tests.
