# Conversation Attachments implementation ledger

This delivery ledger preserves reviewable implementation scope, append-only transitions,
and resumable work while the roadmap owner remains focused on normative design.

> **Not revalidated since the Rust cutover:** No record in this ledger is newer than 2026-12-08, when
> the Python implementation was removed. An `implemented` or `validated` row can describe that
> removed code. Confirm it in the Rust sources before you rely on it, then append a dated row. The
> [constitution traceability register](../../../config/constitution-traceability.json) holds the current state.

## Implementation status

### Implementation scope

| Area | State | Evidence | Notes |
|------|-------|----------|-------|
| Vendor-neutral attachment metadata | implemented | [`conversation_channel.py`](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/crates/ports/fdai-ports/src/migrated/providers/conversation_channel.rs), [`test_channel_gateway.py`](https://github.com/dotnetpower/fdai/blob/68d2b06b9568f35a92428a00fd1daf81e3261053/_archive/python/services/core-control-plane/tests/conversation/test_channel_gateway.py) | `ChannelAttachment` and `InboundTurn` enforce bounded opaque metadata. No vendor adapter is implied by these contracts. |
| Explicit attachment purpose | implemented | [`attachment_directive.py`](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/crates/core/fdai-domain-core/src/migrated/conversation/attachment_directive.rs), [`test_attachment_directive.py`](https://github.com/dotnetpower/fdai/blob/68d2b06b9568f35a92428a00fd1daf81e3261053/_archive/python/services/core-control-plane/tests/core/conversation/test_attachment_directive.py) | Exact leading directives select handover intent; prose and filenames do not. |
| Channel ingestion gateway seam | implemented | [`channel_gateway.py`](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/crates/core/fdai-domain-core/src/migrated/conversation/channel_gateway.rs), [`test_channel_gateway.py`](https://github.com/dotnetpower/fdai/blob/68d2b06b9568f35a92428a00fd1daf81e3261053/_archive/python/services/core-control-plane/tests/conversation/test_channel_gateway.py) | The gateway accepts an injected ingestor and fails closed when one is absent. It is not a concrete protected-ingestion implementation. |
| Slack attachment metadata | implemented | Operator `channel_edge/slack_ingress.py`; focused ingress checks | The signed adapter retains bounded opaque metadata and discards payload URLs. Production rejects attachment turns while protected ingestion remains unavailable; no private-file fetcher is present. |
| Teams attachment metadata | implemented | Operator `channel_edge/teams_ingress.py`; focused ingress checks | The authenticated adapter retains bounded opaque metadata and discards payload URLs. Production rejects attachment turns while protected ingestion remains unavailable; no endpoint resolver or private-file fetcher is present. |
| Protected channel ingestion composition | not-started | This document's protected-ingestion contract | No concrete ingestor currently connects channel bytes to scanning, extraction, indexing, and citations. |
| Web chat document references | in-progress | [`document_refs.py`](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/services_rs/operator-service/src/migrated/families/conversation/document_refs.rs), [`test_conversation_document_refs.py`](https://github.com/dotnetpower/fdai/blob/68d2b06b9568f35a92428a00fd1daf81e3261053/_archive/python/services/operator-service/tests/test_conversation_document_refs.py) | Bounded parsing, the eight-reference cap, uniqueness, canonical hyphenated UUID syntax, principal-scoped resolution, uniform denial, missing-resolver 501, contained resolver failure, and order/canonical-form integrity checks are implemented and focused-tested. The versioned semantic envelope and production resolver composition do not yet carry resolved citations. |
| Web chat inline vision path | in-progress | [`composer-attachments.view.tsx`](../../../console/src/deck/composer-attachments.view.tsx), [`backend-context.ts`](../../../console/src/deck/backend-context.ts), [`conversation_images.py`](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/services_rs/core-control-plane/src/migrated/fdai/delivery/conversation_images.rs), [`postgres_conversation_images.py`](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/services_rs/core-control-plane/src/migrated/fdai/delivery/persistence/postgres_conversation_images.rs) | Console capture, request serialization, bounded image repositories, migrations, and historical rendering exist. The Operator semantic envelope and local narrator currently discard image attachments, and production does not bind the image repository to chat routes. |
| Document image OCR | implemented | [`processing.py`](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/services_rs/document-processing-worker/src/migrated/adapters/processing.rs), [`production.py`](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/services_rs/document-processing-worker/src/migrated/production.rs), [`test_ingestion_adapter_readiness.py`](https://github.com/dotnetpower/fdai/blob/68d2b06b9568f35a92428a00fd1daf81e3261053/_archive/python/services/document-processing-worker/tests/test_ingestion_adapter_readiness.py) | The document worker binds bounded Document Intelligence `prebuilt-read` when an OCR endpoint is configured and otherwise fails closed. This does not complete channel or inline-chat ingestion. |

### Implementation history

| Date | State | Change | Evidence | Remaining |
|------|-------|--------|----------|-----------|
| 2026-09-16 | implemented | Refreshed the shared semantic-intent source digest after Browser evidence localization moved between Console catalogs; no attachment source, contract, count, data access, or authority changed. | PR #1109 CI run `34988599311`; generated semantic-intent coverage; focused artifact equality checks `4 passed`. | No conversation-attachment work remains for this deterministic digest refresh. |
| 2026-09-14 | implemented | Removed silent attachment loss from the post-decomposition Operator edge and rejected unsupported enablement at startup. | `current change`; focused environment, composition, Slack, Teams, and pipeline checks. | Bind a versioned handoff to agent-owned ingestion, private vendor fetchers, ordered citations, and governed runtime evidence. |
| 2026-08-13 | in-progress | Reconciled the design with current contracts, adapters, composition, Console code, and tests without reconstructing earlier provenance. | Current source and focused checks listed in the scope table. | Vendor adapters, protected ingestion, web document resolution, the server inline-image path, and governed runtime receipts remain open. |
| 2026-08-16 | in-progress | Added the bounded `document_refs` request contract and its principal-scoped, fail-closed resolution boundary ahead of semantic processing. | `pytest services/operator-service/tests/test_conversation_document_refs.py` passed 12 focused tests covering syntax and non-canonical UUID rejection, the eight-reference cap, uniqueness, uniform denial, missing-resolver 501, contained resolver failure, and reordered or substituted citation refusal. | Carry resolved citations into the versioned semantic envelope and bind a production resolver over PostgreSQL document metadata. |
| 2026-11-30 | in-progress | Recorded Pure-Rust workspace cutover per [ADR-0005](../../roadmap/architecture/decisions/0005-pure-rust-runtime-cutover.md); active implementation now lives in the Pure-Rust Cargo workspace (`Cargo.toml`, `crates/`, `services_rs/`, `console_rs/`, `lifecycle_rs/`, `extensions_rs/`, `tools_rs/`, `benchmarks_rs/`, `migrations/`) and pre-cutover Python files are archived read-only under `_archive/python/`. | `rust_cutover_manifest.json` (`cutover_complete: true`); `Cargo.toml` (28 crates); `fdai-xtask` (`verify`, `check-migrations`, `check-hygiene`). | Complete the open verification or operational items below under the Pure-Rust workspace. |

### Remaining work

- [x] Implement signed Slack and authenticated Teams inbound adapters that retain only bounded
  opaque attachment metadata and reject it before queue admission while protected ingestion is off.
- [ ] Implement private vendor fetchers with server-owned endpoint resolution, credential scoping,
  redirect refusal, host allowlists, and streamed byte limits.
- [ ] Compose a concrete channel ingestor through malware, protection, extraction, indexing,
  authorization, citation, and handover paths.
- [x] Add the bounded `document_refs` request contract to the Operator conversation family and
  resolve it through principal-scoped document authorization before semantic processing.
- [ ] Carry resolved `document_refs` citations into the versioned semantic envelope, bind a
  production resolver over authoritative PostgreSQL document metadata, and add route-level tests.
- [ ] Complete the server inline-image parser, byte and media validation, repository binding,
  semantic transport, vision narrator input, history metadata, and authenticated retrieval path.
- [ ] Capture governed runtime receipts before marking any end-to-end attachment path validated.
