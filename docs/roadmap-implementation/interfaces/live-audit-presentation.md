---
title: Live and Audit Presentation Implementation
---
# Live and Audit Presentation Implementation

This ledger records the focused [presentation contract](../../roadmap/interfaces/live-audit-presentation.md).
Local browser evidence is separate from protected source delivery and deployment.

> **Not revalidated since the Rust cutover:** No record in this ledger is newer than 2026-12-08, when
> the Python implementation was removed. An `implemented` or `validated` row can describe that
> removed code. Confirm it in the Rust sources before you rely on it, then append a dated row. The
> [constitution traceability register](../../../config/constitution-traceability.json) holds the current state.

## Implementation status

### Implementation scope

| Area | State | Evidence | Notes |
|------|-------|----------|-------|
| Live progress, states, layout, and fullscreen | validated | `live-card-parity.spec.ts` 5 passed on standard 5273; focused Live/Tooltip tests and typecheck | Native and expanded views preserve details, tooltips, Escape and focus. Source cards do not fabricate progress. |
| Repeatable Sample stories | implemented | `operations.sample.test.ts`; declared resource/action checks; Sample replay browser case | Twelve initial stories and tier-specific stage timing remain synthetic-only. |
| Audit bounded record review | validated | `audit-workspace.spec.ts` 8 passed; authenticated 25-record inspection and paired geometry | 1232 x 620 desktop workspace, all 50 fixture rows retained, keyboard selection and bounded scroll verified. |
| Audit authoritative summary and record context | implemented | `test_operator_service_postgres.py` focused audit checks; `api.test.ts`; `audit.model.test.ts`; `audit-workspace.spec.ts` | The Operator API computes complete retained-query counts, retained startup chain evidence, current hash-link gaps, and kind-aware context. Synthetic browser evidence and a read-only local ledger projection do not replace exact-revision authenticated rendering. |
| Responsive and visual comparison | validated | Paired masked desktop captures and authenticated/Sample 993/390/320 English/Korean checks | Shared navigation and truthful data text can differ from the synthetic specimen. |

### Implementation history

| Date | State | Change | Evidence | Remaining |
|------|-------|--------|----------|-----------|
| 2026-10-28 | implemented | Replaced the generic not-observed text on Live cards with cause-specific wording (failed, finished without a reason, pending, shadow mode) and plain-language source reason codes that keep the raw code visible. | `current change`; `live.absence.test.ts` (5 passed), Console typecheck, full Console unit suite (4084 passed), production build and entry budget (149,691 gzip of 150,000), `live-absence.spec.ts` English/Korean at 1440/993/390 px against a synthetic runtime stream. | Core still omits `reason` and `scope` from ordinary decisions; sending them with the event is not done. No authenticated runtime rendering was captured. |
| 2026-09-16 | implemented | Replaced unconditional Audit summary placeholders with server-owned counts and integrity observations, normalized retained source-observation and nested action records, and made non-action fields explicitly inapplicable. | `current change`; 20 focused Python cases, 22 Console tests, Console typecheck, strict mypy on 5 source files, and 9 desktop-first browser scenarios passed. | Retain authenticated standard-port evidence from the exact delivered revision; governed deployment evidence remains separate. |
| 2026-09-15 | validated | Completed the eight bounded Live/Audit UI refinements without changing the static mocks or operational authority. | Current change; focused unit/type checks, 5 Live and 8 Audit browser scenarios, paired local screenshots and measured geometry. | Protected delivery and deployed-revision evidence remain separate. |
| 2026-11-30 | in-progress | Recorded Pure-Rust workspace cutover per [ADR-0005](../../roadmap/architecture/decisions/0005-pure-rust-runtime-cutover.md); active implementation now lives in the Pure-Rust Cargo workspace (`Cargo.toml`, `crates/`, `services_rs/`, `console_rs/`, `lifecycle_rs/`, `extensions_rs/`, `tools_rs/`, `benchmarks_rs/`, `migrations/`) and pre-cutover Python files are archived read-only under `_archive/python/`. | `rust_cutover_manifest.json` (`cutover_complete: true`); `Cargo.toml` (28 crates); `fdai-xtask` (`verify`, `check-migrations`, `check-hygiene`). | Complete the open verification or operational items below under the Pure-Rust workspace. |

### Remaining work

- [x] Complete card progress/state coverage, KPI/header alignment, fullscreen, repeatable Sample,
  Audit width/context/query alignment, and non-truncating record review using the checks above.
- [ ] Retain an authenticated standard-port rendering of the authoritative summary and
  source-observation context from the exact delivered revision.
- [ ] Retain equivalent exact-revision evidence in the governed deployment environment.
