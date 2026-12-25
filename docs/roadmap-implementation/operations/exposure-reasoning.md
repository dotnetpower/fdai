# Exposure Reasoning implementation ledger

This delivery ledger preserves reviewable implementation scope, append-only transitions,
and resumable work while the roadmap owner remains focused on normative design.

## Implementation status

### Implementation scope

| Area | State | Evidence | Notes |
|------|-------|----------|-------|
| P0 competency and API Management path corpus | not-started | [Design](../../roadmap/operations/exposure-reasoning.md#p0-corpus) | E1-E6 and the positive, refuted, and unknown cases are specified; no executable corpus exists. |
| P1 endpoint extraction and API Management reads | not-started | [Design](../../roadmap/operations/exposure-reasoning.md#azure-collection) | No collector exists. |
| P2 mechanisms and T0 path evaluation | not-started | [Design](../../roadmap/operations/exposure-reasoning.md#bounded-inference) | No mechanism catalog or evaluator exists, and the two planned LinkTypes are not declared. |
| P3 authorized HTTPS HEAD observation | not-started | [Design](../../roadmap/operations/exposure-reasoning.md#authorized-listener-observations) | No probe exists. |
| P4 T1 structural candidate ranking | not-started | [Design](../../roadmap/operations/exposure-reasoning.md#t1-and-t2-candidates) | No ranking exists. |
| P5 T2 residual proposal lane | not-started | [Design](../../roadmap/operations/exposure-reasoning.md#t1-and-t2-candidates) | No proposal lane or model adapter exists. |
| S1-S5 capability composition | not-started | [Design](../../roadmap/operations/exposure-reasoning.md#capability-composition-reasoning) | No contract, proof engine, source binding, evaluation, or qualification check exists. |

### Implementation history

| Date | State | Change | Evidence | Remaining |
|------|-------|--------|----------|-----------|
| 2026-12-25 | not-started | Recovered the Exposure Reasoning design, which had not been merged, as English and Korean documents. An earlier local Python prototype was never merged, so no implementation is carried over. | `current change`; [issue #3003](https://github.com/dotnetpower/fdai/issues/3003); owning design documents and this ledger. Documentation only. | P0-P5 and S1-S5. |

### Remaining work

- [ ] P0: a committed, frozen corpus covers E1-E6 and the positive, refuted, and unknown API
  Management path cases, and records whether existing `Resource` objects answer every question.
- [ ] P1: focused tests cover custom domains, unavailable sources, pagination scope, and ETag drift.
- [ ] P2: focused tests cover positive, refuted, unknown, stale, conflicting, partial, cyclic, and
  budget cases for the five mechanisms.
- [ ] P3: a mock transport confirms HEAD only, Host/SNI, no credentials, denial, and cancellation.
- [ ] P4: focused tests show that suggestions create no findings and declare no safety.
- [ ] P5: focused tests cover digest, citation, disagreement, disabled-path, and no-retry behavior.
- [ ] S1-S5: each step meets its exit condition in the
  [delivery plan](../../roadmap/operations/exposure-reasoning.md#competency-led-delivery-plan).
