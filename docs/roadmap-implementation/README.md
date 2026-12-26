# Roadmap implementation ledgers

This directory keeps implementation state separate from normative roadmap design. Each English
ledger mirrors one canonical owner below `docs/roadmap/` and preserves scope, append-only history,
evidence, and observable remaining work.

## Layout

| Roadmap owner | Delivery ledger |
|---------------|-----------------|
| `docs/roadmap/<area>/<name>.md` | `docs/roadmap-implementation/<area>/<name>.md` |

The bilingual roadmap owners link to the same English canonical ledger from `Related docs` or
`관련 문서`. Ledgers do not have Korean copies because implementation history is a stable engineering
record rather than duplicated user-facing design prose.

## Update contract

- Keep normative design, authority boundaries, and public contracts in the roadmap owner.
- Keep current implementation scope and remaining work in the ledger.
- Append material transitions to implementation history without editing recorded rows.
- Cite reviewable repository paths, focused checks, issues, commits, or governed receipts.
- Keep each ledger at or below 400 lines. Split append-only history before exceeding the bound.
- Keep one authoritative status source. While an owner still has an inline `## Implementation
  status` section, that section stays authoritative. Migrate the owner before you record work in the
  mirrored ledger.

## Records from before the Rust cutover

The Python implementation was removed on 2026-12-08. Most ledgers were written before that date, and
no gate checks that the files they cite still exist.

- A ledger that carries the notice **Not revalidated since the Rust cutover** has no newer record.
  Treat its `implemented` and `validated` rows as history until somebody confirms them in the Rust
  sources and appends a dated row.
- A ledger without the notice has at least one newer record, but its older rows can still describe
  removed code.
- Remove the notice only after every scope row is confirmed or corrected.
- The [constitution traceability register](../../config/constitution-traceability.json) holds the
  current state of each constitutional requirement, and a Rust test fails when it cites a missing
  file.

The scripts that checked ledgers and moved inline sections were Python and were removed too. Until a
replacement exists, move a section by hand and keep its recorded rows unchanged.
