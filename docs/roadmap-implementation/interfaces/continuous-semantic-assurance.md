# Continuous Semantic Assurance implementation ledger

This delivery ledger tracks the bounded implementation and evidence needed to run semantic
assurance continuously without coupling a fixed corpus count to an unrelated roadmap package.

> **Not revalidated since the Rust cutover:** No record in this ledger is newer than 2026-12-08, when
> the Python implementation was removed. An `implemented` or `validated` row can describe that
> removed code. Confirm it in the Rust sources before you rely on it, then append a dated row. The
> [constitution traceability register](../../../config/constitution-traceability.json) holds the current state.

## Implementation status

### Implementation scope

| Area | State | Evidence | Notes |
|------|-------|----------|-------|
| Exact-source Golden derivation | implemented | `eval/golden-dataset/`; `build_golden_dataset.py`; question-universe and golden-dataset checks | The current source derives 35 logical expectations across 8 wording styles and 2 locales. The count is not a permanent contract. |
| Repository-bound corpus manifest | implemented | `scripts/automation/build_semantic_assurance_corpus.py`; `eval/golden-dataset/corpus-manifest.json`; `tests/integration/evaluation/test_semantic_assurance_corpus.py` | Deterministically counts Golden variants, all five evidence-posture partitions of a Reader-scoped operational declaration universe, and both reviewed regression overlays. Exact source, release, grammar, and case-identity digests preserve provenance without questions or operational claims. |
| E10/E11 source-bound corpus refresh | implemented | `current change`; versioned state and metric collection functions; regenerated corpus manifest; official builder `--check` | The exact ontology release and 16004 repository-only cases are current. This is provenance only and does not certify live answers or operational evidence. |
| Typed full-corpus oracle | implemented | `golden_question_dataset.py`; `golden_question_certification.py`; `golden-semantic-campaign*.ts`; focused checks | Acceptance reads typed frames, capabilities, paths, evidence, limitations, dispositions, pressure, and authority. It does not compare answer prose. |
| Strict and seeded release gates | validated | [Ontology Query Randomized Assurance](../../roadmap/interfaces/ontology-query-randomized-assurance.md); governed 2026-08-20 baseline | Strict v2 passed 22/22 and seeded assurance passed 100/100 for its exact certified source. Later revisions require new evidence. |
| Full current corpus certification | in-progress | [Continuous Question Space](../../roadmap/interfaces/continuous-question-space.md); authenticated no-T2 runner and readiness gate | The current full corpus has not retained one uninterrupted exact-source passing artifact. Partial and suffix runs remain diagnostic only. |
| Change-focused selection | in-progress | Question identity, novelty, adequacy, metamorphic, and release-assurance contracts | Deterministic identities and coverage dimensions exist. A source-diff-to-case selection receipt is not yet the shared entry point for every semantic change. |
| Scheduled delta and periodic full assurance | in-progress | Question schedule, workload-principal receipt, due gate, campaign ledger, and shared one-shot runner | Fail-closed scheduling foundations exist. Server-owned workload scope mapping, deployed shadow scheduling, and reviewed cost and cadence evidence remain open. |
| Subscription tag ActionType corpus refresh | implemented | `remediate.subscription-tag-add`, `remediate.kubernetes-network-policy`; regenerated `corpus-manifest.json`; official builder `--check` | The repository-only corpus now has 16244 cases and zero exclusions. The refresh is provenance only and grants no live qualification or execution authority. |

### Implementation history

| Date | State | Change | Evidence | Remaining |
|------|-------|--------|----------|-----------|
| 2026-11-04 | implemented | Regenerated `eval/golden-dataset/corpus-manifest.json` after adding `Ownable.yaml` and explicit 91-ObjectType question-perspective mappings in `question_perspectives.py`. | `current change`; `build_semantic_assurance_corpus.py --check`; `test_semantic_assurance_corpus.py` (`4 passed`, `19084` repository-only cases, zero exclusions). | Existing full-corpus certification and scheduling exits remain open; this refresh is not live assurance. |
| 2026-11-01 | implemented | Regenerated `eval/golden-dataset/corpus-manifest.json` after Kubernetes Pod diagnosis/recovery and rollout reducer hardening (`S024`-`S028`) updated the declaration partition's ontology release, principal manifest, and case identity digests (#2818). | `current change`; `build_semantic_assurance_corpus.py --check`; `16244` repository-only cases, zero exclusions. | Existing full-corpus certification and scheduling exits remain open; this refresh is not live assurance. |
| 2026-11-01 | implemented | Regenerated `eval/golden-dataset/corpus-manifest.json` after `incident_queries.py` and `governed_document_queries.py` hardening (`G002`, `G032`) updated the declaration partition's ontology release, principal manifest, and case identity digests. | `current change`; `build_semantic_assurance_corpus.py --check`; `16244` repository-only cases, zero exclusions. | Existing full-corpus certification and scheduling exits remain open; this refresh is not live assurance. |
| 2026-11-01 | implemented | Regenerated `eval/golden-dataset/corpus-manifest.json` after ontology query function handler hardening (`F048`-`F075`) updated the declaration partition's ontology release, principal manifest, and case identity digests (#2760). | `current change`; `build_semantic_assurance_corpus.py --check`; `tests/integration/evaluation/test_semantic_assurance_corpus.py` passed (`16244` repository-only cases, zero exclusions). | Existing full-corpus certification and scheduling exits remain open; this refresh is not live assurance. |
| 2026-10-30 | implemented | Regenerated the source-bound corpus after the `remediate.kubernetes-network-policy` ActionType changed the structural catalog source. | `current change`; official corpus builder write and `--check`; 16244 repository-only cases, zero exclusions. | Existing full-corpus certification and scheduling exits remain open; this refresh is not live assurance. |
| 2026-10-23 | implemented | Regenerated the source-bound corpus after the subscription tag ActionType changed the structural catalog source. | `current change`; official corpus builder write and `--check`; 16164 repository-only cases, zero exclusions. | Existing full-corpus certification and scheduling exits remain open; this refresh is not live assurance. |
| 2026-10-19 | implemented | Added a non-mutating question-bank equality mode, its source-sensitive fast gate and explicit question-bank-before-semantic-corpus order in the official generation chain. Restored unchanged shared Console catalogs by keeping feature-only strings in lazy route catalogs. | Current change; exact CI `39196349170` attempt 1 regression job `117879915763`; local CI/artifact/scope selection 159 passed, including a temporary-copy stale-source/no-write regression; full official derived-artifact `--check` passed with 16004 repository-only cases and zero exclusions. | Source consistency is not live certification, an independent observation, source authorization or operational effect. Existing full-corpus and scheduling exits remain open. |
| 2026-10-07 | implemented | Regenerated the source-bound corpus after E10 state-list and E11 metric-collection FunctionType revisions changed the ontology release and declaration identities. | [Issue #1964](https://github.com/dotnetpower/fdai/issues/1964); `current change`; official builder equality check passed with 16004 cases and zero exclusions. | Retain exact-source governed certification; no operational qualification is claimed. |
| 2026-08-24 | in-progress | Established continuous semantic assurance as the owner of full-corpus, change-focused, release, and scheduled validation. Removed the direct 70-case campaign from OI-11 completion and retained OI-11's focused action-draft classification boundary. | `current change`; bilingual owner, roadmap links, exact structured corpus counts, and existing typed assurance contracts. | Bind deterministic changed-case selection, retain one uninterrupted full current-corpus artifact, and complete workload-principal scheduled shadow evidence. |
| 2026-09-27 | implemented | Materialized one source-bound, content-free corpus manifest with deterministic Golden, complete posture-partitioned declaration, and regression-overlay denominators; the declaration generator's per-run safety cap is retained rather than sampling cases. | `current change`; `scripts/automation/build_semantic_assurance_corpus.py`; `eval/golden-dataset/corpus-manifest.json`; `tests/integration/evaluation/test_semantic_assurance_corpus.py`; focused manifest and Golden dataset checks. | Bind selected-case execution and retain exact-source governed certification and schedule evidence. |
| 2026-09-28 | implemented | Regenerated the corpus manifest after the alert ActionType `1.1.0` release changed the declaration partition's ontology release, principal manifest, and case identity digests. Case, locale, posture, and exclusion counts are unchanged. | `current change`; official `build_semantic_assurance_corpus.py` write and `--check`; `tests/integration/evaluation/` passed 38 cases; CI regression shard 4/4 of run 36378638061 reproduced the stale manifest. | None for this refresh. |
| 2026-11-30 | in-progress | Recorded Pure-Rust workspace cutover per [ADR-0005](../../roadmap/architecture/decisions/0005-pure-rust-runtime-cutover.md); active implementation now lives in the Pure-Rust Cargo workspace (`Cargo.toml`, `crates/`, `services_rs/`, `console_rs/`, `lifecycle_rs/`, `extensions_rs/`, `tools_rs/`, `benchmarks_rs/`, `migrations/`) and pre-cutover Python files are archived read-only under `_archive/python/`. | `rust_cutover_manifest.json` (`cutover_complete: true`); `Cargo.toml` (28 crates); `fdai-xtask` (`verify`, `check-migrations`, `check-hygiene`). | Complete the open verification or operational items below under the Pure-Rust workspace. |
| 2026-12-27 | not-started | No Rust program, test, or workflow runs the question corpus. The Python generators and campaigns of the older rows are gone; the files remain as data | `current change`; source reading; no test was run | A runner for the corpus, a release gate |

### Remaining work

- [x] Emit one source-bound corpus manifest whose derived denominator includes every current locale,
  wording style, evidence posture, generated declaration case, and focused regression overlay
  (`eval/golden-dataset/corpus-manifest.json`; focused manifest and Golden dataset checks).
- [ ] Bind semantic source changes to a deterministic affected-case selection receipt and require the
  strict bilingual gate plus every selected case before accepting the focused change.
- [ ] Retain one uninterrupted full-corpus certification for the exact integrated source with no
  pressure signal, typed oracle failure, capability substitution, unsupported operational claim,
  or authority violation.
- [ ] Complete the server-owned workload Reader mapping and retain scheduled delta-first shadow
  evidence before enabling a recurring cadence.
- [ ] Define the reviewed periodic full-run cadence from measured duration, provider pressure,
  token use, and cost. Do not encode a permanent question count or unconditional polling loop.
